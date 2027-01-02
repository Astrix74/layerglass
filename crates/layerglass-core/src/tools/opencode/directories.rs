//! Registers sources in OpenCode load order. Rules use registration order directly, with later
//! sources taking precedence. Tool discovery and source registration follow the same chain of
//! ancestor directories.
//! <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/discovery.ts>
use super::{extensions::Extensions, instructions::Fallback};
use crate::fs::{disk, paths};
use crate::model::declaration::{Category, Reason, Scope, State};
use crate::sources::{Discovery, Fact};
use crate::sources::{Format, Inventory, Observed, references::Watch, text};
use std::path::{Path, PathBuf};

/// Maximum number of ancestor levels to search.
const MAX_ANCESTORS: usize = 32;

/// The index passed to the rules after registration.
pub(super) struct Sources {
    /// Skill, command, and subagent files with their OpenCode IDs.
    pub extensions: Extensions,
    /// The fallback file ID and the unreadable file ID, in that order, when the choice of default
    /// instructions depends on an unreadable file.
    pub doubtful: Vec<(usize, usize)>,
}

/// List discovery and source registration use the same range of OpenCode ancestor directories, from
/// farthest to nearest.
pub(super) fn directories(roots: &crate::Roots, project: &Path) -> Vec<PathBuf> {
    let mut chain: Vec<_> = roots.ancestors(project).take(MAX_ANCESTORS).collect();
    chain.reverse();
    chain
}

/// The upper bound for default instruction searches. Inside the home folder, the search stops
/// there. Outside it, the search stops at the repository root or checks only the project itself if
/// there's no repository.
/// <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/plugin/instruction.ts>
fn instruction_root(scan: &Discovery<'_>, project: &Path) -> PathBuf {
    if project.starts_with(&scan.roots.home) {
        return scan.roots.home.clone();
    }
    scan.roots
        .ancestors(project)
        .take(MAX_ANCESTORS)
        .find(|dir| {
            [".git", ".hg"].iter().any(|name| {
                let marker = dir.join(name);
                paths::real_dir(&marker).is_some() || paths::real_file(&marker).is_some()
            })
        })
        .unwrap_or_else(|| project.to_path_buf())
}

/// Registers compatibility skills, global configuration, direct settings at each level, each
/// level's `.opencode`, the project-specific personal directory, system configuration, then
/// administrator settings. Skips ancestors that match global sources to avoid counting personal
/// configuration twice.
pub(super) fn collect(scan: &mut Discovery<'_>, project: Option<&Path>) -> (Sources, bool) {
    let home = scan.roots.home.clone();
    let config = match scan.home {
        Some(home) => home.to_path_buf(),
        None => scan
            .named_home("XDG_CONFIG_HOME", ".config")
            .join("opencode"),
    };
    let system = scan
        .roots
        .system_path("Library/Application Support/opencode");
    let global: Vec<_> = [
        &config,
        &system,
        &home.join(".claude"),
        &home.join(".agents"),
    ]
    .into_iter()
    .filter_map(|dir| paths::real_dir(dir))
    .collect();
    let repeated = |dir: &Path| paths::real_dir(dir).is_some_and(|real| global.contains(&real));
    let chain = match project {
        // When OpenCode starts in the global configuration directory itself, check only that
        // directory's own project entry points.
        Some(project) if repeated(project) => vec![project.to_path_buf()],
        Some(project) => directories(scan.roots, project),
        None => vec![],
    };
    let scope = |dir: &Path| {
        if Some(dir) == project {
            Scope::Project
        } else {
            Scope::Parent
        }
    };
    let mut found = Sources {
        extensions: Extensions::default(),
        doubtful: vec![],
    };

    for name in [".claude", ".agents"] {
        scan.layer(Scope::Compatibility, home.join(name));
        found.extensions.skills(scan, "skills");
        for dir in &chain {
            let dir_scope = scope(dir);
            let dir = dir.join(name);
            if !repeated(&dir) {
                scan.layer(dir_scope, dir);
                found.extensions.skills(scan, "skills");
            }
        }
    }

    scan.layer(Scope::Personal, config.clone());
    directory(scan, &mut found.extensions, true);
    let mut fallback = Fallback::default();
    fallback.file(scan, "AGENTS.md");
    scan.layer(Scope::Compatibility, home.join(".claude"));
    fallback.file(scan, "CLAUDE.md");
    found.doubtful.extend(fallback.doubtful());

    let top = project.map(|project| instruction_root(scan, project));
    for dir in &chain {
        if repeated(dir) {
            continue;
        }
        scan.layer(scope(dir), dir.clone());
        scan.file("opencode.json", Category::Settings);
        scan.file("opencode.jsonc", Category::Settings);
        if top.as_ref().is_some_and(|top| dir.starts_with(top)) {
            let mut fallback = Fallback::default();
            fallback.file(scan, "AGENTS.md");
            fallback.file(scan, "CLAUDE.md");
            found.doubtful.extend(fallback.doubtful());
        }
    }
    for dir in &chain {
        let dir_scope = scope(dir);
        let dir = dir.join(".opencode");
        if !repeated(&dir) {
            scan.layer(dir_scope, dir);
            directory(scan, &mut found.extensions, false);
        }
    }

    let pending = project.is_some() && overlay(scan, &config, &system, &mut found.extensions);
    scan.layer(Scope::System, system);
    directory(scan, &mut found.extensions, false);
    managed(scan);
    (found, pending)
}

/// Registers settings files before extension directories in a configuration directory.
fn directory(scan: &mut Discovery<'_>, extensions: &mut Extensions, personal: bool) {
    scan.file("opencode.json", Category::Settings);
    scan.file("opencode.jsonc", Category::Settings);
    terminal(scan, personal);
    extensions.directory(scan);
}

/// Terminal settings. Version 2.x reads only the global `cli.json`. If it's missing, OpenCode
/// migrates the global `tui.json` once. It no longer reads legacy files elsewhere.
/// <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/cli/src/config/migrate.ts>
fn terminal(scan: &mut Discovery<'_>, personal: bool) {
    let legacy = super::legacy(scan.version);
    let migrated =
        personal && !legacy && scan.file("cli.json", Category::TerminalSettings).is_some();
    for name in ["tui.json", "tui.jsonc"] {
        let index = scan.catalog.files.len();
        let present = scan.file(name, Category::TerminalSettings).is_some();
        let read = legacy || personal && !migrated && name == "tui.json";
        if present && !read {
            scan.record(
                index,
                Fact::new(
                    Category::TerminalSettings,
                    name,
                    State::Disabled,
                    Reason::NotRead,
                    None,
                ),
            );
        }
    }
}

/// Administrator settings distributed through configuration profiles. Uses only one file,
/// preferring the current user's file over the system-wide file.
fn managed(scan: &mut Discovery<'_>) {
    scan.layer(
        Scope::Managed,
        scan.roots.system_path("Library/Managed Preferences"),
    );
    let owner = scan.roots.user_name.as_deref().and_then(|user| {
        if Path::new(user).file_name()?.to_str()? != user {
            return None;
        }
        scan.file(
            &format!("{user}/ai.opencode.managed.plist"),
            Category::Settings,
        )
    });
    scan.fixed(
        scan.root.join("ai.opencode.managed.plist"),
        Category::Settings,
        owner,
    );
}

/// Places the project-specific personal directory between the project and system levels. Reports
/// whether a potentially effective directory couldn't be located.
/// <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config.ts#L434-L447>
fn overlay(
    scan: &mut Discovery<'_>,
    config: &Path,
    system: &Path,
    extensions: &mut Extensions,
) -> bool {
    let base = config.join("project");
    if super::legacy(scan.version) || paths::real_dir(&base).as_deref() != Some(&base) {
        return false;
    }
    let folder = |name| paths::real_dir(&base.join(name)).is_some();
    if disk::read_dir(&base).is_ok_and(|entries| !entries.flatten().any(folder)) {
        return false;
    }
    let (mut flag, mut all) = (None, None);
    let mut flags = |probe: &mut Discovery<'_>| {
        for i in 0..probe.catalog.files.len() {
            let row = &probe.catalog.files[i];
            if row.kind != Category::Settings || row.shadowed_by.is_some() || row.problem.is_some()
            {
                continue;
            }
            if let Some(doc) = probe.json(i)
                && super::rows::collect(&doc, false)
                    .iter()
                    .any(super::settings::experimental)
            {
                let enabled = |key: &str| doc.data["experimental"][key].as_bool();
                flag = enabled("project_overlay");
                all = enabled("all_flags").or(all);
            }
        }
    };
    flags(scan);
    // Administrator settings read later can also determine the switch value.
    Inventory::collect(
        scan.roots,
        None,
        None,
        None,
        &|_, _| Format::Jsonc,
        &mut Observed::default(),
        |upper| {
            upper.layer(Scope::System, system.to_owned());
            upper.file("opencode.json", Category::Settings);
            upper.file("opencode.jsonc", Category::Settings);
            managed(upper);
            flags(upper);
        },
    );
    if !flag.or(all).unwrap_or(false) {
        return false;
    }
    scan.watch_dynamic(&base, config, Watch::Tree);
    let Some(id) = project_id(scan) else {
        return true;
    };
    let dir = base.join(id);
    if paths::real_dir(&dir).as_ref() != Some(&dir) || crate::sources::private(&dir) {
        return !paths::missing(&dir);
    }
    scan.layer(Scope::Configured, dir);
    directory(scan, extensions, false);
    false
}

/// Git remotes take precedence over cached IDs. The cache can't determine which directory to use if
/// worktrees, configuration references, or remotes might change the ID.
/// <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/project.ts#L392-L407>
fn project_id(scan: &mut Discovery<'_>) -> Option<String> {
    let git = crate::sources::repository(scan.roots, scan.project?, false).join(".git");
    paths::real_file(&git.join("HEAD"))?;
    if paths::real_dir(&git)? != git {
        return None;
    }
    let mut read = |name: &str| {
        let path = git.join(name);
        scan.watch_dynamic(&path, &git, Watch::File);
        if disk::is_link(&path) {
            return None;
        }
        crate::sources::single_link(&text::stamp(&path)?).ok()?;
        let read = text::read_member(&path, &git)?;
        (read.state == crate::model::FileState::Text).then_some(read.text)
    };
    for name in ["config", "config.worktree"] {
        if !paths::missing(&git.join(name)) {
            let config = read(name)?.to_ascii_lowercase();
            if config.contains("remote") || config.contains("include") {
                return None;
            }
        }
    }
    let cached = read("opencode")?;
    let id = cached.trim();
    let safe = id
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c));
    (safe && !id.is_empty() && id != "global").then(|| id.to_owned())
}
