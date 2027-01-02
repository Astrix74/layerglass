//! Commands from Claude Code and Cursor plugin bundles. Each Markdown file in the commands
//! directory defines a slash command. Commands load only if the configuration specifies `plugins`.
//! The agent's skill allow list also limits them.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/skills/discovery/command-specs.ts>
use super::agents::Roster;
use super::header::{self, Reading};
use super::includes::Config;
use super::merged::Node;
use super::plugins::Plugin;
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{Discovery, Fact, TreeRules, declarations::described};
use std::path::{Path, PathBuf};

/// Maximum command name length.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/skills/discovery/command-name.ts>
const LENGTH: usize = 32;

/// A command file.
struct Entry {
    file: usize,
    /// The index of the plugin that owns the command.
    plugin: usize,
    /// The path relative to the commands directory. Supplies the name when none is specified.
    local: PathBuf,
}

/// All registered commands.
#[derive(Default)]
pub(super) struct Commands {
    entries: Vec<Entry>,
}

impl Commands {
    /// Registers a command directory for the current plugin at index `plugin`. Files registered
    /// since `first` belong to this plugin. Its `SKILL.md` files are already registered as skills.
    /// OpenClaw also treats them as commands, but Layerglass shows each file only once.
    pub(super) fn collect(
        &mut self,
        scan: &mut Discovery<'_>,
        plugin: usize,
        dir: &str,
        first: usize,
    ) {
        let root = scan.root.join(dir);
        let known: Vec<PathBuf> = scan.catalog.paths[first..].to_vec();
        let start = scan.catalog.files.len();
        let rules = TreeRules {
            ignore_case: true,
            hidden: false,
            follow_links: false,
            known: &known,
            ..TreeRules::new(&[".md"])
        };
        scan.tree(dir, Category::Commands, rules);
        for file in start..scan.catalog.files.len() {
            let path = &scan.catalog.paths[file];
            let local = path.strip_prefix(&root).unwrap_or(path).to_path_buf();
            self.entries.push(Entry {
                file,
                plugin,
                local,
            });
        }
    }
}

/// Determines the state of each command.
pub(super) fn apply(
    scan: &mut Discovery<'_>,
    commands: Commands,
    plugins: &[Plugin],
    roster: &Roster,
    config: &Config,
) {
    let open = configured(&config.root);
    for entry in commands.entries {
        let file = entry.file;
        if scan.catalog.files[file].problem.is_some() {
            scan.incomplete_source(file);
            continue;
        }
        let plugin = &plugins[entry.plugin];
        // OpenClaw treats malformed front matter as absent.
        let header = match header::read(scan, file) {
            Reading::Read(header) => header,
            Reading::Invalid(_) => header::Header::default(),
            Reading::Unclear => {
                scan.incomplete_source(file);
                continue;
            }
        };
        let (raw, line) = match &header.name {
            Some((name, line)) => (name.clone(), Some(*line)),
            None => (default_name(&entry.local), None),
        };
        let (state, reason) = (State::Selected, Reason::DeclaredHere);
        let mut fact = Fact::new(Category::Commands, &typed(&raw), state, reason, line);
        fact.invocation(Some(format!("/{}", fact.key)), None, &[]);
        fact.description = header.description.as_deref().and_then(described);
        if let Some((state, reason, related)) = plugin.closed {
            fact.set(state, reason, related);
        } else if header.hidden {
            fact.set(State::Disabled, Reason::DeclaredHere, None);
        } else if !open {
            fact.set(State::Disabled, Reason::SwitchedOff, config.file);
        } else if let Some(source) = unlisted(roster, plugin, &raw) {
            fact.set(State::Disabled, Reason::SwitchedOff, Some(source));
        }
        scan.record(file, fact);
    }
}

/// Checks whether the configuration specifies any plugin settings. An empty `plugins` section
/// doesn't count.
fn configured(root: &Node) -> bool {
    let get = |path: &[&str]| root.get("plugins").and_then(|plugins| plugins.at(path));
    get(&["enabled"]).and_then(Node::switch).is_some()
        || [&["allow"][..], &["deny"], &["load", "paths"]]
            .iter()
            .any(|path| get(path).is_some_and(|list| !list.items().is_empty()))
        || [&["slots"][..], &["entries"]]
            .iter()
            .any(|path| get(path).is_some_and(|map| map.members().next().is_some()))
}

/// Returns the file containing the skill allow list if none of the agents that can see the plugin
/// can use the command.
fn unlisted(roster: &Roster, plugin: &Plugin, name: &str) -> Option<usize> {
    let mut source = None;
    for agent in &roster.agents {
        if plugin.workspace.is_some() && plugin.workspace != agent.workspace {
            continue;
        }
        match &agent.skills {
            Some((names, place)) if !names.contains(name) => source = Some(place.file),
            _ => return None,
        }
    }
    source
}

/// Derives a missing name from the file path, joining components with colons.
fn default_name(local: &Path) -> String {
    let parts: Vec<_> = local
        .with_extension("")
        .iter()
        .map(|part| part.to_string_lossy().into_owned())
        .collect();
    parts.join(":")
}

/// Builds the name users type. Converts it to lowercase, separates alphanumeric runs with
/// underscores, and limits it to 32 characters.
fn typed(name: &str) -> String {
    let lower = name.trim().to_lowercase();
    let parts: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect();
    let mut name = parts.join("_");
    name.truncate(LENGTH);
    if name.is_empty() {
        "skill".to_owned()
    } else {
        name
    }
}
