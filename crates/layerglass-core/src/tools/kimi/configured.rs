//! Expands `extra_skill_dirs` and `extra_agent_dirs`. Resolves relative paths from the repository
//! root and reads only directories in the home directory or current project. Explains why other
//! paths are skipped.
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/skill/catalog/skillRoots.ts>
use super::configs::Configs;
use super::directories::Project;
use super::extensions::{Extensions, Gap, Tier};
use super::toml;
use crate::fs::paths;
use crate::model::declaration::{Category, Reason, Scope, State};
use crate::sources::{Discovery, Fact, references::MAX_INCLUDES};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Hidden directories a declared path can traverse. All are known configuration directories.
pub(super) const HIDDEN: &[&str] = &[
    ".agents",
    ".claude",
    ".codex",
    ".config",
    ".kimi",
    ".kimi-code",
];

/// The names of the two settings and the content they specify.
const SETTINGS: [(&str, Category); 2] = [
    ("extra_skill_dirs", Category::Skills),
    ("extra_agent_dirs", Category::Agents),
];

/// Registers files in additional directories and indicates in the configuration whether each
/// directory is usable.
pub(super) fn collect(
    scan: &mut Discovery<'_>,
    configs: &Configs,
    project: Option<&Project>,
    extensions: &mut Extensions,
) {
    let mut roots: Vec<_> = extensions
        .workspaces()
        .map(|(_, root)| root.to_owned())
        .collect();
    roots.dedup();
    for (name, kind) in SETTINGS {
        let mut found = Vec::new();
        if let Some(file) = configs.unread {
            // Unreadable configuration may specify additional directories.
            extensions
                .gaps
                .push(Gap::everything(kind, Tier::Extra, file));
        }
        let used = configs.effective(&[name]).map(|(config, _)| config.file);
        for config in &configs.layers {
            let Some(dirs) = config.valid(name).and_then(Value::as_array) else {
                continue;
            };
            if dirs.len() > MAX_INCLUDES {
                scan.incomplete_source(config.file);
            }
            for (n, dir) in dirs.iter().take(MAX_INCLUDES).enumerate() {
                let location = toml::at(&config.doc, &[name, &n.to_string()]);
                let mut fact = Fact::new(
                    kind,
                    dir.as_str().unwrap_or(name),
                    State::Selected,
                    Reason::DeclaredHere,
                    location,
                );
                fact.documented = Some(vec![name.to_owned()]);
                if used != Some(config.file) {
                    fact.set(State::Overridden, Reason::HigherPriority, used);
                } else if let Some(dir) = dir.as_str() {
                    if let Some(lower) = configs
                        .layers
                        .iter()
                        .rev()
                        .find(|other| other.file < config.file && other.valid(name).is_some())
                    {
                        fact.set(State::Selected, Reason::HigherPriority, Some(lower.file));
                    }
                    let mut missed = None;
                    let mut available = false;
                    let relative = kind == Category::Skills
                        && dir != "~"
                        && !dir.starts_with("~/")
                        && Path::new(dir).is_relative();
                    let main = locate(scan, dir, project);
                    let other = roots
                        .iter()
                        .skip(1)
                        .filter(|_| relative)
                        .map(|root| root.join(dir));
                    let extra =
                        other.map(|target| locate(scan, &target.to_string_lossy(), project));
                    let targets = std::iter::once(main).chain(extra);
                    for (index, target) in targets.enumerate() {
                        match target {
                            Ok((scope, path)) => {
                                found.push((index, scope, path, config.file));
                                available = true;
                            }
                            Err(error) if error.exists || missed.is_none() => missed = Some(error),
                            Err(_) => {}
                        }
                    }
                    if let Some(Missed { reason, exists }) = missed
                        && (!available || exists)
                    {
                        fact.set(State::Unconfirmed, reason, None);
                        if exists {
                            scan.catalog.incomplete = true;
                            extensions
                                .gaps
                                .push(Gap::everything(kind, Tier::Extra, config.file));
                        }
                    }
                }
                scan.record(config.file, fact);
            }
        }
        // Search by workspace first, then in configuration order.
        // <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/skill/catalog/skillRoots.ts#L101-L115>
        found.sort_by_key(|item| item.0);
        for (_, scope, path, file) in found {
            let first = scan.catalog.files.len();
            scan.layer(scope, path);
            extensions.extra(scan, kind);
            scan.declared_by(first, file);
        }
    }
}

/// Locates the repository root again in each additional directory and uses only the first
/// occurrence of each skill directory.
/// <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/skill/catalog/skillRoots.ts#L41-L65>
pub(super) fn additional<'a>(
    scan: &mut Discovery<'_>,
    project: &Project,
    file: Option<usize>,
    dirs: impl Iterator<Item = &'a str>,
    extensions: &mut Extensions,
) -> Option<Reason> {
    let mut missing = None;
    for (index, name) in dirs.enumerate() {
        if index == MAX_INCLUDES {
            missing = Some(Reason::IncompleteSource);
            break;
        }
        let target = locate(scan, name.trim(), Some(project)).and_then(|(_, dir)| {
            let root = crate::sources::repository(scan.roots, &dir, false);
            locate(scan, &root.to_string_lossy(), Some(project))
        });
        match target {
            Ok((scope, root)) => {
                let first = scan.catalog.files.len();
                scan.layer(scope, root);
                extensions.workspace(scan);
                if let Some(file) = file {
                    scan.declared_by(first, file);
                }
            }
            Err(missed) => missing = missing.or(Some(missed.reason)),
        }
    }
    if missing.is_some() {
        scan.catalog.incomplete = true;
        if let Some(file) = file {
            extensions
                .gaps
                .push(Gap::everything(Category::Skills, Tier::Project, file));
        }
    }
    missing
}

/// A directory that wasn't read.
struct Missed {
    reason: Reason,
    /// Whether the directory might contain anything. False if it's known to be missing.
    exists: bool,
}

/// Checks a declared directory and returns its access scope and location. The user's setup page has
/// no project, so it can't resolve relative paths.
fn locate(
    scan: &mut Discovery<'_>,
    name: &str,
    project: Option<&Project>,
) -> Result<(Scope, PathBuf), Missed> {
    let home = scan.roots.home.clone();
    let absolute = name == "~" || name.starts_with("~/") || Path::new(name).is_absolute();
    let base = match project {
        Some(project) => &project.root,
        None if absolute => &home,
        None => {
            return Err(Missed {
                reason: Reason::EntryPointRequired,
                exists: true,
            });
        }
    };
    let dir = scan.roots.resolve(name, base);
    let mut bases = Vec::new();
    if let Some(project) = project {
        bases.push((Scope::Project, project.current.as_path()));
        bases.push((Scope::Parent, project.root.as_path()));
    }
    bases.push((Scope::Configured, home.as_path()));
    match scan.declared_folder(&dir, &bases, HIDDEN) {
        Ok(scope) => Ok((scope, dir)),
        Err(reason) => Err(Missed {
            reason,
            exists: !paths::missing(&dir),
        }),
    }
}
