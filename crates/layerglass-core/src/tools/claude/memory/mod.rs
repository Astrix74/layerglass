//! Discovers Claude instructions, rules, and auto memory. The tool and project pages both use the
//! combined effective settings and retain files, imports, and reasons for disabling them together.
//! Project scans read instructions along the ancestor chain, project rules, and auto memory. See
//! <https://code.claude.com/docs/en/memory>.

/// Files containing instructions, along with their imports and links.
mod imports;
/// The mode, exclusion rules, and auto memory directory for this read.
mod options;

use crate::fs::paths::{self, Roots};
use crate::model::{Group, Item, Kind, KindId, MemoryOff, Source};
use crate::reading::Builder;
use crate::sources::repo;
use crate::tools::claude::settings::Effective;
use imports::{Entry, Timing, add};
use options::Mode;
pub(super) use options::Options;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The selection already made for the tool page. Each project copies only IDs and loading stages to
/// avoid parsing all personal links again.
pub(super) struct Selection {
    /// Version, mode, and path exclusion criteria.
    options: Options,
    /// The earliest loading stage for each instruction ID based on the real file.
    active: HashMap<String, Timing>,
}

/// Lists managed instructions, personal instructions, and personal rules in that order on the tool
/// page. Saves the selection for projects to inherit.
pub(super) fn kind(
    roots: &Roots,
    home: &Path,
    options: Options,
    b: &mut Builder,
) -> (Kind, Selection) {
    let (kind, active) = personal(roots, home, &options, b);
    (kind, Selection { options, active })
}

/// Evaluates personal and managed instructions under the given selection rules. Projects reuse this
/// process when they change the exclusions.
fn personal(
    roots: &Roots,
    home: &Path,
    options: &Options,
    b: &mut Builder,
) -> (Kind, HashMap<String, Timing>) {
    let mut items = Vec::new();
    let mut seen = HashMap::new();
    for (path, source) in [
        (super::managed_path(roots, "CLAUDE.md"), Source::Managed),
        (home.join("CLAUDE.md"), Source::User),
    ] {
        if paths::real_file(&path).is_some() {
            add(
                roots,
                b,
                &mut items,
                entry(path, Group::ClaudeMd, source, None),
                &mut Vec::new(),
                options,
                &mut seen,
            );
        }
    }
    // In Claude Code 2.1.345, InstructionsLoaded includes rules whose names start with a dot in
    // .claude/rules but excludes them elsewhere.
    for path in b.files_below_with_hidden(&home.join("rules"), "md") {
        add(
            roots,
            b,
            &mut items,
            entry(path, Group::Rules, Source::User, None),
            &mut Vec::new(),
            options,
            &mut seen,
        );
    }
    imports::prefer_active(&mut items, &seen);
    (listed(items), seen)
}

/// The directory key for auto memory. In the installed version of Claude Code, each path character
/// other than an ASCII letter, digit, or hyphen becomes a hyphen.
pub(super) fn project_folder_name(dir: &Path) -> String {
    dir.to_string_lossy()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect()
}

/// Collects instructions and project rules along the project's ancestor chain and auto memory
/// shared by the repository. Keeps the reason for skipping each existing file that wasn't selected.
/// Returns the project's own kind and updated copies of tool page items that differ in this
/// project.
pub(super) fn in_project(
    roots: &Roots,
    home: &Path,
    dir: &Path,
    effective: &Effective,
    setup: &Selection,
    external_approved: Option<bool>,
    b: &mut Builder,
) -> (Kind, Vec<Item>) {
    let mut options = Options::read(effective, setup.options.version.as_deref());
    // Another rule may still import the same file after the first importer is excluded. Reuse the
    // content to recompute the parent, depth, and loading conditions.
    let (changed, mut seen) = if options.same_selection(&setup.options) {
        (Vec::new(), setup.active.clone())
    } else {
        let (kind, active) = personal(roots, home, &options, b);
        (kind.items, active)
    };
    // Personal instructions and their imports need no project approval. For project and local
    // instructions, only the current working directory determines whether a path is external.
    options.workspace = Some((
        paths::real_dir(dir).unwrap_or_else(|| dir.to_owned()),
        external_approved,
    ));
    let mut items = Vec::new();
    let mut chain: Vec<_> = roots.ancestors(dir).collect();
    chain.reverse();
    let found_claude = chain
        .iter()
        .flat_map(|folder| claude_files(roots, folder))
        .any(|(path, _)| paths::real_file(&path).is_some());
    let agents = options.mode == Mode::Both || (options.mode == Mode::Either && !found_claude);
    // Finish imports before listing AGENTS.md files that weren't selected directly. A descendant
    // CLAUDE.md can import the same file from an ancestor directory.
    let mut inactive_agents = Vec::new();
    for folder in &chain {
        // Watch only names that affect instruction selection. Avoid watching ancestor directories
        // recursively.
        if !roots.home.starts_with(folder) && folder != &roots.system {
            b.watch_names(
                folder.clone(),
                &["CLAUDE.md", "CLAUDE.local.md", "AGENTS.md", ".claude"],
            );
            b.watch_names(folder.join(".claude"), &["CLAUDE.md", "AGENTS.md", "rules"]);
        }
        for (path, source) in claude_files(roots, folder) {
            if paths::real_file(&path).is_some() {
                add(
                    roots,
                    b,
                    &mut items,
                    entry(path, Group::ClaudeMd, source, None),
                    &mut Vec::new(),
                    &options,
                    &mut seen,
                );
            }
        }
        for path in [folder.join("AGENTS.md"), folder.join(".claude/AGENTS.md")] {
            let Some(real) = paths::real_file(&path) else {
                continue;
            };
            if !agents {
                inactive_agents.push((items.len(), path, real));
                continue;
            }
            add(
                roots,
                b,
                &mut items,
                entry(path, Group::ClaudeMd, Source::Project, None),
                &mut Vec::new(),
                &options,
                &mut seen,
            );
        }
    }
    // In 2.1.345, InstructionsLoaded reports rules above the working directory even when that
    // directory is itself a repository. The personal reader already handles personal rules at user
    // scope. Watch only the specified rules directories recursively to avoid watching entire parent
    // directories.
    for folder in &chain {
        if folder == &roots.home {
            continue;
        }
        let rules = folder.join(".claude/rules");
        b.watch_tree(rules.clone());
        for path in b.files_below_with_hidden(&rules, "md") {
            add(
                roots,
                b,
                &mut items,
                entry(path, Group::Rules, Source::Project, None),
                &mut Vec::new(),
                &options,
                &mut seen,
            );
        }
    }
    let mut inserted = 0;
    for (position, path, real) in inactive_agents {
        if !seen.contains_key(&imports::instruction_id(&real)) {
            // Preserve the original discovery positions and the relative order of loaded
            // instructions and rules.
            let mut inactive = Vec::new();
            add(
                roots,
                b,
                &mut inactive,
                entry(
                    path,
                    Group::ClaudeMd,
                    Source::Project,
                    Some(if options.mode == Mode::Legacy {
                        MemoryOff::UnsupportedVersion
                    } else {
                        MemoryOff::InstructionMode
                    }),
                ),
                &mut Vec::new(),
                &options,
                &mut seen,
            );
            let index = position + inserted;
            inserted += inactive.len();
            items.splice(index..index, inactive);
        }
    }
    let keyed_on = repo::of(roots, dir).map_or_else(|| dir.to_path_buf(), |repo| repo.main);
    let default = home
        .join("projects")
        .join(project_folder_name(&keyed_on))
        .join("memory");
    let (memory, off) = options::auto_directory(roots, default, effective);
    if paths::real_dir(&memory).is_none() {
        b.watch_reference(&memory);
    }
    b.watch_tree(memory.clone());
    for path in b.files_below(&memory, "md") {
        add(
            roots,
            b,
            &mut items,
            entry(path, Group::ClaudeMd, Source::AutoMemory, off),
            &mut Vec::new(),
            &options,
            &mut seen,
        );
    }
    imports::prefer_active(&mut items, &seen);
    (listed(items), changed)
}

/// The three forms of Claude instructions in an ancestor directory. The tool page already reads
/// personal files.
fn claude_files(roots: &Roots, folder: &Path) -> Vec<(PathBuf, Source)> {
    [
        (folder.join("CLAUDE.md"), Source::Project),
        (folder.join(".claude/CLAUDE.md"), Source::Project),
        (folder.join("CLAUDE.local.md"), Source::Local),
    ]
    .into_iter()
    .filter(|(path, _)| !(folder == roots.home && path.ends_with(".claude/CLAUDE.md")))
    .collect()
}

/// Directly discovered files have no importing parent and start at import depth zero.
fn entry(path: PathBuf, group: Group, source: Source, off: Option<MemoryOff>) -> Entry {
    Entry {
        path,
        group,
        source,
        parent: None,
        hops: 0,
        off,
    }
}

/// The fixed structure of the instructions kind. Each item's file ID opens its contents.
fn listed(items: Vec<Item>) -> Kind {
    Kind {
        id: KindId::ClaudeMd,
        files: Vec::new(),
        items,
        unread: Vec::new(),
    }
}
