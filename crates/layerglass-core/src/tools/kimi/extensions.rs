//! Registers Kimi Code skill and agent files and records the order used to resolve name collisions.
//! `definitions` checks validity and disabled state and resolves collisions. For skills, see
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/skill/catalog/fileSkillDiscovery.ts>.
//! For agents, see
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/project/projectAgentProfileLoader/internal/agentFileDiscovery.ts>.
use super::directories::register;
use super::header;
use crate::fs::paths;
use crate::model::declaration::{Category, Scope};
use crate::sources::{Discovery, TreeRules, tree::Package};
use std::path::{Path, PathBuf};

const SKILL: &str = "SKILL.md";

/// Search depth below the source directory, which counts as level zero. Skill directories can be
/// one level deeper.
const DEPTH: usize = 8;

/// The source layer. Skills and agents reverse the priority of user and additional directories. See
/// [`Tier::rank`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tier {
    Plugin,
    /// The user directory and the shared `~/.agents` directory.
    User,
    Extra,
    /// The `.kimi-code` and `.agents` directories at the repository root.
    Project,
    ManagedPlugin,
}

impl Tier {
    /// Higher ranks take precedence. Administrator plugins rank highest and user-installed plugins
    /// lowest. Between them, skills prefer project, user and additional directories in that order.
    /// Agents prefer project, additional and user directories. See
    /// <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/skill/catalog/skillSource.ts>
    /// and
    /// <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/app/agentProfileCatalog/agentProfileContribution.ts>.
    pub(super) fn rank(self, kind: Category) -> u8 {
        match (self, kind) {
            (Self::ManagedPlugin, _) => 4,
            (Self::Plugin, _) => 0,
            (Self::Project, _) => 3,
            (Self::User, Category::Skills) | (Self::Extra, Category::Agents) => 2,
            _ => 1,
        }
    }
}

/// A file's order within a layer, first by source directory and then by position within that
/// directory. Lower values load first. The first file loaded wins a name collision.
pub(super) type Order = (usize, Vec<(u8, String)>);

/// A skill or agent file.
pub(super) struct Entry {
    pub file: usize,
    pub tier: Tier,
    pub order: Order,
    /// The name derived from the path. Absent when the source directory itself is unreadable and
    /// could contain any name.
    pub id: Option<String>,
    /// The owning plugin's position in [`Plugins::list`](super::plugins::Plugins::list), absent for
    /// files outside plugins.
    pub plugin: Option<usize>,
}

impl Entry {
    /// Whether this is the plugin skill directory's own `SKILL.md` instead of one from a nested
    /// skill directory.
    pub(super) fn is_root(&self) -> bool {
        self.order.1 == own_order()
    }
}

/// The position of the source directory's own `SKILL.md` after skill directories and before
/// standalone `.md` files.
fn own_order() -> Vec<(u8, String)> {
    vec![(1, String::new())]
}

/// A source whose unread content could change which definition wins a name collision.
pub(super) struct Gap {
    pub kind: Category,
    /// The affected name, conventionally taken from the directory or filename. Absent when the
    /// entire source is unreadable.
    pub id: Option<String>,
    pub tier: Tier,
    pub order: Order,
    /// The unreadable file or the configuration declaring this source.
    pub file: usize,
}

impl Gap {
    /// The entire source is unreadable and could contain any name.
    pub(super) fn everything(kind: Category, tier: Tier, file: usize) -> Self {
        Self {
            kind,
            id: None,
            tier,
            order: (0, Vec::new()),
            file,
        }
    }
}

/// A source directory already traversed.
struct Root {
    kind: Category,
    tier: Tier,
    /// The registered location, used to check whether it contains a later source.
    start: PathBuf,
    /// The resolved location. Two entry points in the same layer that lead to the same directory
    /// trigger only one read.
    real: Option<PathBuf>,
}

/// All skill and agent files in registration order.
#[derive(Default)]
pub(super) struct Extensions {
    /// All files, with each skill directory listed before its child skills.
    pub entries: Vec<Entry>,
    /// Sources that couldn't be expanded.
    pub gaps: Vec<Gap>,
    /// Source directories already traversed. The index gives the order within a layer.
    roots: Vec<Root>,
}

impl Extensions {
    /// The workspace for each project skill source. Both sources in a workspace share one candidate
    /// per name.
    pub(super) fn workspaces(&self) -> impl Iterator<Item = (usize, &Path)> {
        self.roots.iter().enumerate().filter_map(|(index, root)| {
            if root.kind != Category::Skills || root.tier != Tier::Project {
                return None;
            }
            Some((index, root.start.parent()?.parent()?))
        })
    }

    /// Registers the `skills` and `agents` directories in `dir`.
    pub(super) fn shared(
        &mut self,
        scan: &mut Discovery<'_>,
        scope: Scope,
        dir: PathBuf,
        tier: Tier,
    ) {
        scan.layer(scope, dir);
        self.tree(scan, "skills", Category::Skills, tier);
        self.tree(scan, "agents", Category::Agents, tier);
    }

    /// An additional workspace contributes only its two project skill directories. It supplies no
    /// instructions or agents.
    pub(super) fn workspace(&mut self, scan: &mut Discovery<'_>) {
        for dir in [".kimi-code/skills", ".agents/skills"] {
            self.tree(scan, dir, Category::Skills, Tier::Project);
        }
    }

    /// The current layer is itself an additional directory specified in the settings.
    pub(super) fn extra(&mut self, scan: &mut Discovery<'_>, kind: Category) {
        self.tree(scan, "", kind, Tier::Extra);
    }

    /// Registers a skill directory listed in the manifest of plugin `n`, whose directory is the
    /// current layer. The skill directory's own `SKILL.md` also counts as a skill.
    pub(super) fn plugin_skills(&mut self, scan: &mut Discovery<'_>, n: usize, dir: &str) {
        let first = self.entries.len();
        let tier = plugin_tier(scan);
        self.tree(scan, dir, Category::Skills, tier);
        self.own_skill(scan, &Path::new(dir).join(SKILL).to_string_lossy(), tier);
        self.belong(first, n);
    }

    /// The current layer is the directory of plugin `n`. If the plugin specifies no skill
    /// directory, its own `SKILL.md` defines the skill.
    pub(super) fn plugin_root_skill(&mut self, scan: &mut Discovery<'_>, n: usize) {
        let first = self.entries.len();
        let tier = plugin_tier(scan);
        self.own_skill(scan, SKILL, tier);
        self.belong(first, n);
    }

    /// Registers an agent directory inside the current layer, which is the directory of plugin `n`.
    pub(super) fn plugin_agents(&mut self, scan: &mut Discovery<'_>, n: usize, dir: &str) {
        let first = self.entries.len();
        let tier = plugin_tier(scan);
        self.tree(scan, dir, Category::Agents, tier);
        self.belong(first, n);
    }

    /// Registers the source directory's own `SKILL.md`.
    fn own_skill(&mut self, scan: &mut Discovery<'_>, path: &str, tier: Tier) {
        let Some(file) = register(scan, path, Category::Skills) else {
            return;
        };
        let folder = scan.catalog.paths[file].parent().and_then(Path::file_name);
        self.entries.push(Entry {
            file,
            tier,
            order: (self.roots.len().saturating_sub(1), own_order()),
            id: folder.map(|name| name.to_string_lossy().into_owned()),
            plugin: None,
        });
    }

    /// Marks files starting at `first` as belonging to plugin `n`.
    fn belong(&mut self, first: usize, n: usize) {
        for entry in &mut self.entries[first..] {
            entry.plugin = Some(n);
        }
    }

    /// Traverses a source directory and records newly registered files.
    fn tree(&mut self, scan: &mut Discovery<'_>, dir: &str, kind: Category, tier: Tier) {
        let start = scan.root.join(dir);
        let real = paths::real_dir(&start);
        let repeated = real.is_some()
            && self
                .roots
                .iter()
                .any(|root| root.kind == kind && root.tier == tier && root.real == real);
        if repeated {
            return;
        }
        let root = self.roots.len();
        let inside = |root: &Root| root.kind == kind && start.starts_with(&root.start);
        let covered = self.roots.iter().any(inside);
        self.roots.push(Root {
            kind,
            tier,
            start: start.clone(),
            real,
        });
        // When the repository root is the home directory, the user directory doubles as the project
        // directory. Use the higher layer.
        let mut known = Vec::new();
        for entry in &mut self.entries {
            let row = scan.catalog.files[entry.file].kind;
            let path = &scan.catalog.paths[entry.file];
            if row == kind && path.starts_with(&start) {
                known.push(path.clone());
                if tier.rank(kind) > entry.tier.rank(kind) {
                    entry.tier = tier;
                    entry.order.0 = root;
                }
            }
        }
        // If an earlier source contains this one, all its files are already registered. If only
        // subdirectories were registered, read the rest.
        if covered && !known.is_empty() {
            return;
        }
        let first = scan.catalog.files.len();
        let rules = TreeRules {
            known: &known,
            ..rules(kind)
        };
        scan.tree(dir, kind, rules);
        // The hidden directory filter doesn't affect standalone skills at the top level.
        // <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/skill/catalog/fileSkillDiscovery.ts#L99-L119>
        if kind == Category::Skills && paths::real_dir(&start).is_some() {
            scan.tree(
                dir,
                kind,
                TreeRules {
                    max_depth: Some(0),
                    accepts: |path, _| {
                        path.file_name()
                            .is_some_and(|name| name.as_encoded_bytes().starts_with(b"."))
                    },
                    known: &known,
                    ..TreeRules::new(&[".md"])
                },
            );
        }
        for file in first..scan.catalog.files.len() {
            let path = &scan.catalog.paths[file];
            let (id, order) = place(&start, path, kind);
            self.entries.push(Entry {
                file,
                tier,
                order: (root, order),
                id,
                plugin: None,
            });
        }
    }
}

/// Who installed the plugin in the current layer.
fn plugin_tier(scan: &Discovery<'_>) -> Tier {
    match scan.scope {
        Scope::Managed => Tier::ManagedPlugin,
        _ => Tier::Plugin,
    }
}

/// Traversal rules. Skips `node_modules` and directories whose names start with a dot. A `SKILL.md`
/// directly inside any of them still counts as a skill.
fn rules(kind: Category) -> TreeRules<'static> {
    if kind == Category::Agents {
        return TreeRules {
            hidden: false,
            max_depth: Some(DEPTH),
            ..TreeRules::new(&[".md"])
        };
    }
    TreeRules {
        hidden: false,
        probe_skipped: true,
        max_depth: Some(DEPTH + 1),
        // Standalone `.md` files count as skills only at the top level of the source directory. A
        // `SKILL.md` at that level doesn't count.
        accepts: |path, depth| path.ends_with(SKILL) != (depth == 0),
        package: Some(Package {
            marker: SKILL,
            descend: header::has_sub_skills,
        }),
        ..TreeRules::new(&[".md"])
    }
}

/// Derives the name and order within a directory from the path. At each level, skill discovery
/// loads skill directories first, then standalone files, then descends into subdirectories. Agent
/// discovery sorts files and directories together by name.
fn place(start: &Path, path: &Path, kind: Category) -> (Option<String>, Vec<(u8, String)>) {
    let Ok(local) = path.strip_prefix(start) else {
        return (None, Vec::new());
    };
    let mut names: Vec<String> = local
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect();
    let packaged = kind == Category::Skills && names.last().is_some_and(|name| name == SKILL);
    if packaged {
        names.pop();
    }
    let id = names.last().map(|name| match name.strip_suffix(".md") {
        Some(stem) if !packaged => stem.to_owned(),
        _ => name.clone(),
    });
    let last = names.len().saturating_sub(1);
    let order = names
        .into_iter()
        .enumerate()
        .map(|(n, name)| {
            let step = match kind {
                Category::Agents => 0,
                _ if n < last => 2,
                _ if packaged => 0,
                _ => 1,
            };
            (step, name)
        })
        .collect();
    (id, order)
}
