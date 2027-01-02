//! Registers ZCode skill, command, and subagent files and derives names from their paths.
//! `definitions` checks validity, disabled status, and precedence for matching names. Plugin
//! contents are also registered here, with separate search rules for plugin skills and subagents.
//! See
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/skills/scan.ts>
//! for skills,
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/commands/index.ts>
//! for commands, and
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/bootstrap/src/subagents.ts>
//! for subagents.
use crate::fs::disk;
use crate::model::declaration::Category;
use crate::sources::{Discovery, TreeRules, tree::Package};
use std::path::{Path, PathBuf};

/// Directory names skipped when searching for skills, plus secret directories Layerglass skips.
/// <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/shared/src/skill-scan-policy.ts>
const SKIPPED_FOLDERS: &[&str] = &[
    "node_modules",
    "dist",
    "build",
    "out",
    "target",
    "vendor",
    "coverage",
    ".cache",
    ".next",
    ".turbo",
    ".venv",
    "__pycache__",
    ".git",
    ".ssh",
    "credentials",
];

/// Command directories have no ignore list. Only secret directories and Git data are excluded.
const PRIVATE_FOLDERS: &[&str] = &[".git", ".ssh", "credentials"];

/// Search depth below the commands directory. The directory itself is at depth zero.
const COMMAND_DEPTH: usize = 12;

/// Looks for `SKILL.md` in the skills directory itself and `SKILL.md` in its immediate
/// subdirectories. Of directories starting with a dot, only `.system` qualifies.
const SKILLS: TreeRules<'static> = TreeRules {
    max_depth: Some(1),
    skip: SKIPPED_FOLDERS,
    accepts: |path, depth| {
        depth == 0
            || path
                .parent()
                .and_then(Path::file_name)
                .and_then(|name| name.to_str())
                .is_some_and(|name| !name.starts_with('.') || name == ".system")
    },
    ..TreeRules::new(&["SKILL.md"])
};

/// If the plugin's skills directory is itself a skill, uses only that skill. Never follows symbolic
/// links.
const PLUGIN_SKILLS: TreeRules<'static> = TreeRules {
    package: Some(Package {
        marker: "SKILL.md",
        descend: |_, _| false,
    }),
    follow_links: false,
    ..SKILLS
};

/// Finds `.md` files case-insensitively down to `COMMAND_DEPTH`.
const COMMANDS: TreeRules<'static> = TreeRules {
    ignore_case: true,
    max_depth: Some(COMMAND_DEPTH),
    skip: PRIVATE_FOLDERS,
    ..TreeRules::new(&[".md"])
};

/// Checks only files directly inside the subagent directory.
const AGENTS: TreeRules<'static> = TreeRules {
    ignore_case: true,
    max_depth: Some(0),
    ..TreeRules::new(&[".md", ".markdown"])
};

/// Accepts only lowercase `.md` extensions in a plugin's subagent directory.
const PLUGIN_AGENTS: TreeRules<'static> = TreeRules {
    max_depth: Some(0),
    ..TreeRules::new(&[".md"])
};

/// An extension file and its position within the source.
pub(super) struct Entry {
    pub file: usize,
    /// Source directory registration order. Earlier registrations take precedence for skills and
    /// commands, later ones for personal and project subagents.
    pub root: usize,
    /// The name derived from the path. Unset if the entire source directory is unreadable because
    /// it could contain any name.
    pub id: Option<String>,
    /// Whether the source directory itself is a symbolic link.
    pub linked_root: bool,
    /// Index of the owning plugin in [`Plugins::list`](super::plugins::Plugins::list), if any.
    pub plugin: Option<usize>,
}

/// All extension files in registration order.
#[derive(Default)]
pub(super) struct Extensions {
    pub entries: Vec<Entry>,
    /// The number of registered source directories.
    roots: usize,
}

impl Extensions {
    /// The `skills` and `commands` directories at the current level.
    pub(super) fn shared(&mut self, scan: &mut Discovery<'_>) {
        self.skills(scan, "skills");
        self.tree(scan, "commands", Category::Commands, COMMANDS, command_id);
    }

    /// A skill directory.
    pub(super) fn skills(&mut self, scan: &mut Discovery<'_>, dir: &str) {
        self.tree(scan, dir, Category::Skills, SKILLS, skill_id);
    }

    /// The `agents` directory at the current level.
    pub(super) fn agents(&mut self, scan: &mut Discovery<'_>) {
        self.tree(scan, "agents", Category::Agents, AGENTS, agent_id);
    }

    /// Registers a skill directory inside plugin `n`, whose directory is the current level.
    pub(super) fn plugin_skills(&mut self, scan: &mut Discovery<'_>, n: usize, dir: &str) {
        self.provided(scan, n, dir, Category::Skills, PLUGIN_SKILLS, skill_id);
    }

    /// Registers a command directory inside plugin `n`, whose directory is the current level.
    pub(super) fn plugin_commands(&mut self, scan: &mut Discovery<'_>, n: usize, dir: &str) {
        self.provided(scan, n, dir, Category::Commands, COMMANDS, command_id);
    }

    /// Registers a subagent directory inside plugin `n`, whose directory is the current level.
    pub(super) fn plugin_agents(&mut self, scan: &mut Discovery<'_>, n: usize, dir: &str) {
        self.provided(scan, n, dir, Category::Agents, PLUGIN_AGENTS, agent_id);
    }

    /// Reserves a registration position for a source that isn't a directory.
    pub(super) fn reserve(&mut self) -> usize {
        self.roots += 1;
        self.roots - 1
    }

    /// Registers a directory in plugin `n`. The manifest can list nested directories. Each file is
    /// registered only once.
    fn provided(
        &mut self,
        scan: &mut Discovery<'_>,
        n: usize,
        dir: &str,
        kind: Category,
        rules: TreeRules<'_>,
        id: fn(&Path, &Path) -> Option<String>,
    ) {
        let known: Vec<PathBuf> = self
            .entries
            .iter()
            .filter(|entry| entry.plugin == Some(n))
            .filter(|entry| scan.catalog.files[entry.file].kind == kind)
            .map(|entry| scan.catalog.paths[entry.file].clone())
            .collect();
        let first = self.entries.len();
        let rules = TreeRules {
            known: &known,
            ..rules
        };
        self.tree(scan, dir, kind, rules, id);
        for entry in &mut self.entries[first..] {
            entry.plugin = Some(n);
        }
    }

    /// Walks one source directory and records newly registered files and their names.
    fn tree(
        &mut self,
        scan: &mut Discovery<'_>,
        dir: &str,
        kind: Category,
        rules: TreeRules<'_>,
        id: fn(&Path, &Path) -> Option<String>,
    ) {
        let start = scan.root.join(dir);
        let linked_root = disk::is_link(&start);
        let first = scan.catalog.files.len();
        let root = self.reserve();
        scan.tree(dir, kind, rules);
        for file in first..scan.catalog.files.len() {
            self.entries.push(Entry {
                file,
                root,
                id: id(&start, &scan.catalog.paths[file]),
                linked_root,
                plugin: None,
            });
        }
    }
}

/// Uses the enclosing directory name for a skill without front matter.
fn skill_id(root: &Path, path: &Path) -> Option<String> {
    let folder = match path.strip_prefix(root).ok()?.components().count() {
        0 => return None,
        // If a first-level directory itself can't be read, use its name.
        1 if !path.ends_with("SKILL.md") => path,
        _ => path.parent()?,
    };
    Some(folder.file_name()?.to_str()?.to_owned())
}

/// Derives the command name from the relative path without its extension. Joins components with
/// colons and lowercases the entire name.
fn command_id(root: &Path, path: &Path) -> Option<String> {
    let local = path.strip_prefix(root).ok()?.to_str()?;
    if !path.extension()?.eq_ignore_ascii_case("md") {
        return None;
    }
    let name = local[..local.len() - ".md".len()].replace(std::path::MAIN_SEPARATOR, ":");
    Some(name.trim().trim_start_matches('/').to_lowercase())
}

/// Uses the filename stem as a fallback ID for a subagent file.
fn agent_id(root: &Path, path: &Path) -> Option<String> {
    if path == root {
        return None;
    }
    Some(path.file_stem()?.to_str()?.to_owned())
}
