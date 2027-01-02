//! Registers files for rules, skills, agents, plugins, workflows, hooks, and MCP in the standard
//! directories. The `manifest` module expands additional entries from manifests. Each module checks
//! validity and resolves name conflicts for its own kind. See
//! <https://antigravity.google/docs/customization-discovery/>.
mod duplicates;

pub(super) use duplicates::{manifest_rank, version};

use super::filter::Filter;
use super::layers::Tier;
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{Discovery, Fact, TreeRules};
use duplicates::{inner_manifest, preference};
use std::cmp::Reverse;
use std::path::{Path, PathBuf};

/// Rule files that always take effect at each directory level.
pub(super) const STANDALONE: [&str; 2] = ["AGENTS.md", "GEMINI.md"];

pub(super) const SKILL: &str = "SKILL.md";

pub(super) const AGENT: &str = "agent.md";

/// Possible manifests in a plugin directory. The first one found wins. See
/// <https://antigravity.google/docs/build-plugins/>.
pub(super) const PLUGIN: [&str; 3] = [
    ".antigravity-plugin/plugin.json",
    "plugin.json",
    ".gemini-plugin/plugin.json",
];

const MANIFESTS: [(&str, Category); 5] = [
    ("agents.json", Category::Agents),
    ("plugins.json", Category::Plugins),
    ("rules.json", Category::Rules),
    ("skills.json", Category::Skills),
    ("workflows.json", Category::Workflows),
];

/// A rule, skill, agent, plugin, or workflow file.
pub(super) struct Entry {
    pub file: usize,
    pub kind: Category,
    pub tier: Tier,
    /// The order in which the source directory was registered. Among items with the same name in
    /// one directory, the first found takes precedence.
    pub source: usize,
    /// The path relative to the source directory. Skills, plugins, and directory-based agents use
    /// the directory path.
    pub local: PathBuf,
    /// The owning plugin's name followed by the ID of its own manifest.
    pub plugin: Option<(String, usize)>,
    /// The manifest that lists this item. Empty for items from standard directories.
    pub listed_by: Option<usize>,
    /// The first occurrence of this file if another path in the same plugin already led to it.
    pub alias_of: Option<usize>,
}

impl Entry {
    /// Records the manifest that lists the item and the plugin it belongs to. An earlier occurrence
    /// of the file at another path takes precedence. Disabled items stay disabled.
    pub(super) fn mark(&self, fact: &mut Fact) {
        fact.listed_by = self.listed_by.map(|file| file as u32);
        fact.owner = self.owner().map(|file| file as u32);
        if let Some(original) = self.alias_of
            && fact.state != State::Disabled
        {
            fact.set(State::Overridden, Reason::HigherPriority, Some(original));
        }
    }

    /// The ID of the owning plugin's manifest.
    pub(super) fn owner(&self) -> Option<usize> {
        self.plugin.as_ref().map(|(_, file)| *file)
    }
}

/// A manifest.
pub(super) struct Manifest {
    pub file: usize,
    pub kind: Category,
    pub tier: Tier,
    /// The base directories to try in order when resolving relative paths.
    pub bases: Vec<PathBuf>,
    /// The source ID. All items in one manifest count as a single source.
    pub source: usize,
    /// The manifest that references this one. Empty for manifests in standard locations.
    pub inherited_by: Option<usize>,
}

/// `exclude` matches by kind and owning plugin, if any. CLI-only skills are exempt.
pub(super) struct Exclusion {
    pub kind: Category,
    pub filter: Filter,
    pub file: usize,
    /// The plugin manifest ID. A plugin's own manifest applies only to that plugin.
    pub plugin: Option<usize>,
}

/// A hook or MCP file.
pub(super) struct Shared {
    pub file: usize,
    pub tier: Tier,
    /// The owning plugin's name and manifest ID.
    pub plugin: Option<(String, usize)>,
}

impl Shared {
    /// A newly registered file. The owning plugin is filled in after parsing the manifest.
    pub(super) fn new(file: usize, tier: Tier) -> Self {
        Self {
            file,
            tier,
            plugin: None,
        }
    }
}

/// All registered content.
#[derive(Default)]
pub(super) struct Sources {
    pub entries: Vec<Entry>,
    pub manifests: Vec<Manifest>,
    pub excluded: Vec<Exclusion>,
    pub hooks: Vec<Shared>,
    /// MCP files and their optional Antigravity-specific configuration, with personal files first.
    pub servers: Vec<(Shared, Option<usize>)>,
    /// The number of registered source directories.
    next: usize,
}

impl Sources {
    /// Registers everything at the current level, either `~/.gemini/config` or the `.agents`
    /// directory at a given level. The directories in `bases` serve as starting points for relative
    /// paths in the manifest.
    pub(super) fn folder(&mut self, scan: &mut Discovery<'_>, tier: Tier, bases: &[PathBuf]) {
        self.standalone(scan, tier);
        self.flat(scan, "rules", Category::Rules, tier);
        self.skills(scan, "skills", tier);
        self.agents(scan, "agents", tier);
        self.plugins(scan, tier);
        self.flat(scan, "workflows", Category::Workflows, tier);
        if tier == Tier::Global {
            self.flat(scan, "global_workflows", Category::Workflows, tier);
        }
        for (name, kind) in MANIFESTS {
            if let Some(file) = scan.register_file_index(name, kind) {
                let source = self.source();
                self.manifests.push(Manifest {
                    file,
                    kind,
                    tier,
                    bases: bases.to_vec(),
                    source,
                    inherited_by: None,
                });
            }
        }
        if let Some(file) = scan.register_file_index("hooks.json", Category::Hooks) {
            self.hooks.push(Shared::new(file, tier));
        }
        if let Some(file) = scan.register_file_index("mcp_config.json", Category::Mcp) {
            self.servers.push((Shared::new(file, tier), None));
        }
    }

    /// The `AGENTS.md` and `GEMINI.md` files at the current level.
    pub(super) fn standalone(&mut self, scan: &mut Discovery<'_>, tier: Tier) {
        let source = self.source();
        for name in STANDALONE {
            if let Some(file) = scan.register_file_index(name, Category::Rules) {
                self.add(file, Category::Rules, tier, source, name.into());
            }
        }
    }

    /// Scans only `.md` files directly in this directory.
    pub(super) fn flat(&mut self, scan: &mut Discovery<'_>, dir: &str, kind: Category, tier: Tier) {
        let rules = TreeRules {
            max_depth: Some(0),
            ..TreeRules::new(&[".md"])
        };
        self.tree(scan, dir, kind, tier, rules, |local| local.to_path_buf());
    }

    /// Looks for `.md` files directly in the agent directory and `agent.md` in its subdirectories.
    pub(super) fn agents(&mut self, scan: &mut Discovery<'_>, dir: &str, tier: Tier) {
        let rules = TreeRules {
            max_depth: Some(1),
            accepts: |path, depth| depth == 0 || path.ends_with(AGENT),
            ..TreeRules::new(&[".md"])
        };
        self.tree(
            scan,
            dir,
            Category::Agents,
            tier,
            rules,
            |local| match local.parent() {
                Some(folder) if local.ends_with(AGENT) && folder != Path::new("") => {
                    folder.to_path_buf()
                }
                _ => local.to_path_buf(),
            },
        );
    }

    /// A skills directory. Looks for `SKILL.md` in each subdirectory or in each version of a skill
    /// package. Uses only one version per package.
    pub(super) fn skills(&mut self, scan: &mut Discovery<'_>, dir: &str, tier: Tier) {
        let rules = TreeRules {
            max_depth: Some(2),
            accepts: |path, depth| {
                depth == 1 || depth == 2 && path.parent().is_some_and(|dir| version(dir).is_some())
            },
            ..TreeRules::new(&[SKILL])
        };
        let first = self.entries.len();
        self.tree(scan, dir, Category::Skills, tier, rules, |local| {
            local
                .components()
                .next()
                .map_or_else(PathBuf::new, |folder| folder.as_os_str().into())
        });
        let mut packages = self.entries.split_off(first);
        packages.sort_by(|a, b| {
            let rank = |entry: &Entry| Reverse(preference(&scan.catalog.paths[entry.file]));
            (&a.local, rank(a)).cmp(&(&b.local, rank(b)))
        });
        self.keep_first(scan, packages, Reason::HigherPriority);
    }

    /// A skills directory in a plugin. A `SKILL.md` directly inside it also defines a skill named
    /// after the directory. The `nested` flag includes subdirectories in the search. Plugins don't
    /// support versioned skill packages. Both the directory and every skill must stay within the
    /// plugin root.
    pub(super) fn plugin_skills(
        &mut self,
        scan: &mut Discovery<'_>,
        dir: &str,
        tier: Tier,
        nested: bool,
    ) {
        let rules = TreeRules {
            allow_shared: false,
            max_depth: Some(usize::from(nested)),
            ..TreeRules::new(&[SKILL])
        };
        let first = self.entries.len();
        self.tree(scan, dir, Category::Skills, tier, rules, |local| {
            local.parent().map_or_else(PathBuf::new, Path::to_path_buf)
        });
        for entry in &mut self.entries[first..] {
            if entry.local == Path::new("") {
                let folder = scan.catalog.paths[entry.file].parent();
                entry.local = folder
                    .and_then(Path::file_name)
                    .map_or_else(PathBuf::new, PathBuf::from);
            }
        }
    }

    /// A plugins directory. Each subdirectory defines one plugin with a single manifest.
    pub(super) fn plugins(&mut self, scan: &mut Discovery<'_>, tier: Tier) {
        let rules = TreeRules {
            max_depth: Some(2),
            accepts: |path, depth| depth == 1 || depth == 2 && inner_manifest(path),
            ..TreeRules::new(&["plugin.json"])
        };
        let first = self.entries.len();
        self.tree(scan, "plugins", Category::Plugins, tier, rules, |local| {
            local
                .components()
                .next()
                .map_or_else(PathBuf::new, |folder| folder.as_os_str().into())
        });
        let mut manifests = self.entries.split_off(first);
        manifests.sort_by(|a, b| {
            let rank = |entry: &Entry| manifest_rank(&scan.catalog.paths[entry.file]);
            (&a.local, rank(a)).cmp(&(&b.local, rank(b)))
        });
        self.keep_first(scan, manifests, Reason::IgnoredCompatibilityFile);
    }

    /// Walks a directory at the current level. The `local` callback maps the file's relative path
    /// to the item's path. If another source already registered the file, adds only a new entry
    /// here.
    fn tree(
        &mut self,
        scan: &mut Discovery<'_>,
        dir: &str,
        kind: Category,
        tier: Tier,
        rules: TreeRules<'_>,
        local: fn(&Path) -> PathBuf,
    ) {
        let root = scan.root.join(dir);
        let first = scan.catalog.files.len();
        let (claimed, known): (Vec<usize>, Vec<PathBuf>) = scan
            .catalog
            .paths
            .iter()
            .enumerate()
            .filter(|(_, path)| rules.covers(&root, path))
            .map(|(file, path)| (file, path.clone()))
            .unzip();
        scan.tree(
            dir,
            kind,
            TreeRules {
                known: &known,
                ..rules
            },
        );
        let mut files: Vec<usize> = (first..scan.catalog.files.len()).collect();
        if !claimed.is_empty() {
            files.extend(claimed);
            files.sort_by_key(|&file| {
                let path = &scan.catalog.paths[file];
                (path.components().count(), path)
            });
        }
        let source = self.source();
        for file in files {
            let path = &scan.catalog.paths[file];
            let relative = path.strip_prefix(&root).unwrap_or(path);
            let local = local(relative);
            self.add(file, kind, tier, source, local);
        }
    }

    /// A new source ID.
    pub(super) fn source(&mut self) -> usize {
        self.next += 1;
        self.next
    }

    /// Adds an item.
    pub(super) fn add(
        &mut self,
        file: usize,
        kind: Category,
        tier: Tier,
        source: usize,
        local: PathBuf,
    ) {
        self.entries.push(Entry {
            file,
            kind,
            tier,
            source,
            local,
            plugin: None,
            listed_by: None,
            alias_of: None,
        });
    }
}
