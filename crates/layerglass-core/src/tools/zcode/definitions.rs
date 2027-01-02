//! Checks validity, disabled status, and precedence for skills, commands, and subagents. The first
//! skill or command found wins. For personal and project subagents, later definitions take
//! precedence. All three kinds use whole definitions without merging fields. Plugin skills and
//! subagents use full names prefixed with the plugin name, such as `docs:review`. Only matching
//! full names compete within each kind. Commands omit the plugin prefix. See
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/skills/index.ts>
//! for skills, `../commands/index.ts` for commands, and
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/bootstrap/src/subagents.ts>
//! for subagents.
use super::extensions::Entry;
use super::names::{Reading, read};
use super::plugins::{Plugin, Plugins};
use super::switches::Switches;
use crate::fs::disk;
use crate::model::{
    ReferenceProblem,
    declaration::{Category, Reason, Scope, State},
};
use crate::sources::{Discovery, Fact, declarations::Origin};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// A declaration eligible for comparison with others of the same name.
struct Definition {
    root: usize,
    at: Origin,
    /// Sort key within a source, used only for subagents.
    order: String,
    /// The plugin name used as a prefix. Unset if the declaration doesn't belong to a plugin or the
    /// name has no plugin prefix.
    plugin: Option<String>,
}

/// An unread source that could affect which definition of the same name takes effect.
pub(super) struct Gap {
    pub kind: Category,
    /// The affected name, conventionally the directory or filename. Unset when the entire source is
    /// unreadable.
    pub id: Option<String>,
    /// The source directory's registration order. Unset if the gap takes precedence over all
    /// sources.
    pub root: Option<usize>,
    /// Limits the effect to names prefixed with this plugin name. Unset when there's no plugin
    /// restriction.
    pub plugin: Option<String>,
    pub file: usize,
}

impl Gap {
    /// Checks whether the gap could contain a higher-priority definition of `item`.
    fn hides(&self, kind: Category, name: &str, item: &Definition) -> bool {
        self.kind == kind
            && self.file != item.at.file
            && self.plugin == item.plugin
            && self.id.as_ref().is_none_or(|id| id == name)
            && self.root.is_none_or(|root| {
                if later_first(kind, item) {
                    root >= item.root
                } else {
                    root <= item.root
                }
            })
    }
}

/// When names match, only personal and project subagents give later registrations precedence. For
/// plugin subagents, the first one found wins.
fn later_first(kind: Category, item: &Definition) -> bool {
    kind == Category::Agents && item.plugin.is_none()
}

/// Evaluates each file in turn, then compares definitions by kind and name. `gaps` lists configured
/// sources that couldn't be expanded.
pub(super) fn apply(
    scan: &mut Discovery<'_>,
    entries: &[Entry],
    plugins: &Plugins,
    switches: &Switches,
    mut gaps: Vec<Gap>,
) {
    // A switch may name a registered symbolic link. Use the registered path mapping to resolve it
    // without accessing the disk again.
    let real: HashMap<PathBuf, PathBuf> = entries
        .iter()
        .filter_map(|entry| {
            let reg = scan.catalog.registry[entry.file].as_ref()?;
            Some((reg.path.clone(), reg.stamp.real.clone()))
        })
        .collect();
    let mut groups: BTreeMap<(Category, String), Vec<Definition>> = BTreeMap::new();
    for entry in entries {
        let file = entry.file;
        let kind = scan.catalog.files[file].kind;
        let plugin = entry.plugin.map(|n| &plugins.list[n]);
        let closed = plugin.and_then(|plugin| plugin.closed);
        let prefix = plugin.and_then(|plugin| prefix(kind, plugin));
        let full = |name: String| match &prefix {
            Some(prefix) => format!("{prefix}:{name}"),
            None => name,
        };
        let id = entry.id.clone().map(full);
        let gap = || Gap {
            kind,
            id: id.clone(),
            root: Some(entry.root),
            plugin: prefix.clone(),
            file,
        };
        if let Some(problem) = scan.catalog.files[file].problem {
            scan.incomplete_source(file);
            // ZCode skips broken symbolic links, so they don't affect definitions of the same name.
            // Disabled plugins have no effect either.
            if problem != ReferenceProblem::BrokenLink && closed.is_none() {
                gaps.push(gap());
            }
            continue;
        }
        if kind == Category::Agents && disk::is_link(&scan.catalog.paths[file]) {
            // Only regular files directly inside the directory count as subagents.
            let name = scan.catalog.entry_name(file);
            let fact = Fact::new(kind, &name, State::Disabled, Reason::LinkNotLoaded, None);
            scan.record(file, fact);
            continue;
        }
        let shown = id.clone().unwrap_or_else(|| scan.catalog.entry_name(file));
        let (name, line) = match read(scan, entry, kind) {
            Reading::Named(name, line) => (full(name), line),
            Reading::Invalid => {
                let fact = Fact::new(
                    kind,
                    &shown,
                    State::Invalid,
                    Reason::InvalidDeclaration,
                    None,
                );
                scan.record(file, fact);
                continue;
            }
            Reading::Unclear => {
                scan.catalog.incomplete = true;
                let fact = Fact::new(
                    kind,
                    &shown,
                    State::Unconfirmed,
                    Reason::IncompleteSource,
                    None,
                );
                scan.record(file, fact);
                if closed.is_none() {
                    gaps.push(gap());
                }
                continue;
            }
        };
        let mut fact = Fact::new(kind, &name, State::Selected, Reason::DeclaredHere, line);
        if let Some((state, reason, related)) = closed {
            fact.set(state, reason, related);
            scan.record(file, fact);
            continue;
        }
        match kind {
            Category::Skills => fact.invocation(Some(format!("${}", fact.key)), Some(true), &[]),
            Category::Commands => fact.invocation(Some(format!("/{}", fact.key)), None, &[]),
            Category::Agents => fact.invocation(Some(format!("@{}", fact.key)), Some(true), &[]),
            _ => {}
        }
        let applies = settle(scan, entry, kind, &name, switches, &real, &mut fact);
        let Some(at) = scan.record(file, fact) else {
            return;
        };
        if applies {
            groups.entry((kind, name)).or_default().push(Definition {
                root: entry.root,
                at,
                order: scan.catalog.paths[file].to_string_lossy().to_lowercase(),
                plugin: prefix,
            });
        }
    }
    commands(scan, plugins, switches, &mut groups);
    for ((kind, name), mut group) in groups {
        if group.iter().any(|item| later_first(kind, item)) {
            group.sort_by(|a, b| (a.root, &a.order).cmp(&(b.root, &b.order)));
            let order: Vec<_> = group.iter().map(|item| item.at).collect();
            adopt(scan, &order);
        } else {
            compare(scan, &mut group);
        }
        for item in &group {
            let gap = gaps.iter().find(|gap| gap.hides(kind, &name, item));
            if let Some(gap) = gap
                && scan.fact(item.at).state == State::Selected
            {
                scan.fact(item.at).set(
                    State::Unconfirmed,
                    Reason::IncompleteSource,
                    Some(gap.file),
                );
            }
        }
    }
}

/// The plugin prefix in the name. Command names omit it.
fn prefix(kind: Category, plugin: &Plugin) -> Option<String> {
    (kind != Category::Commands).then(|| plugin.name.clone())
}

/// Registers inline commands under the plugin manifest that defines them and compares them with
/// other commands.
fn commands(
    scan: &mut Discovery<'_>,
    plugins: &Plugins,
    switches: &Switches,
    groups: &mut BTreeMap<(Category, String), Vec<Definition>>,
) {
    let kind = Category::Commands;
    for command in &plugins.commands {
        let plugin = &plugins.list[command.plugin];
        let mut fact = Fact::new(
            kind,
            &command.name,
            State::Selected,
            Reason::DeclaredHere,
            command.at.clone(),
        );
        fact.description.clone_from(&command.description);
        fact.invocation(Some(format!("/{}", fact.key)), None, &[]);
        let generated = scan.catalog.files[plugin.file]
            .plugin_data
            .as_ref()
            .map(|data| {
                data.join("generated-commands")
                    .join(format!("{}.md", command.name))
            });
        if command.valid == Some(false) {
            fact.set(State::Invalid, Reason::InvalidDeclaration, None);
        } else if let Some((state, reason, related)) = plugin.closed {
            // The command is already on the manifest, so don't link it back to the manifest itself.
            fact.set(state, reason, related.filter(|&file| file != plugin.file));
        } else if let Some(file) = generated.as_deref().and_then(|path| switches.command(path)) {
            fact.set(State::Disabled, Reason::SwitchedOff, Some(file));
        } else if let Some(file) = generated
            .as_deref()
            .and_then(|path| switches.possible(kind, path))
        {
            fact.set(State::Unconfirmed, Reason::EntryPointRequired, Some(file));
        } else if command.valid.is_none() {
            fact.set(State::Unconfirmed, Reason::IncompleteSource, None);
        } else if let Some(file) = switches.unread(kind, true) {
            fact.set(State::Unconfirmed, Reason::IncompleteSource, Some(file));
        }
        let applies = fact.state == State::Selected;
        let Some(at) = scan.record(plugin.file, fact) else {
            return;
        };
        if applies {
            let group = groups.entry((kind, command.name.clone())).or_default();
            group.push(Definition {
                root: command.root,
                at,
                order: String::new(),
                plugin: None,
            });
        }
    }
}

/// Records the effects of switches and entry points. Returns whether the declaration competes with
/// others of the same name. Disabled declarations are excluded before comparison.
fn settle(
    scan: &Discovery<'_>,
    entry: &Entry,
    kind: Category,
    name: &str,
    switches: &Switches,
    real: &HashMap<PathBuf, PathBuf>,
    fact: &mut Fact,
) -> bool {
    let path = &scan.catalog.paths[entry.file];
    let personal = entry.plugin.is_none()
        && !matches!(
            scan.catalog.files[entry.file].scope,
            Scope::Project | Scope::Parent
        );
    let own = match kind {
        Category::Skills => {
            switches.skill(path, real.get(path).unwrap_or(path), |target: &Path| {
                real.get(target).cloned()
            })
        }
        Category::Commands => switches.command(path),
        // The state file affects only personal subagents.
        _ if personal => switches.agent(name),
        _ => None,
    };
    if let Some(file) = switches.off(kind).or(own) {
        fact.set(State::Disabled, Reason::SwitchedOff, Some(file));
        return false;
    }
    if let Some(file) = switches.possible(kind, path).or_else(|| {
        real.get(path)
            .filter(|_| kind == Category::Skills)
            .and_then(|target| switches.possible(kind, target))
    }) {
        fact.set(State::Unconfirmed, Reason::EntryPointRequired, Some(file));
    }
    if kind == Category::Agents && entry.linked_root && entry.plugin.is_none() {
        // The desktop client skips directories that are themselves symbolic links. The command-line
        // client follows them.
        match scan.desktop {
            Some(true) => {
                fact.set(State::Disabled, Reason::LinkNotLoaded, None);
                return false;
            }
            Some(false) => {}
            None => fact.set(State::Unconfirmed, Reason::EntryPointRequired, None),
        }
    }
    if let Some(file) = switches.unread(kind, personal)
        && fact.state == State::Selected
    {
        fact.set(State::Unconfirmed, Reason::IncompleteSource, Some(file));
    }
    true
}

/// Uses only the first skill or command found. Within one source the file system determines the
/// order, so multiple matches leave the outcome uncertain.
fn compare(scan: &mut Discovery<'_>, group: &mut [Definition]) {
    // Lower registration numbers take precedence. Reversing the order puts the winner last.
    group.sort_by_key(|item| std::cmp::Reverse(item.root));
    let Some(top) = group.last().map(|item| item.root) else {
        return;
    };
    let split = group.partition_point(|item| item.root != top);
    let (lower, winners) = group.split_at(split);
    let tied = winners
        .iter()
        .any(|item| !scan.same_file(item.at.file, winners[0].at.file));
    if !tied {
        let order: Vec<_> = group.iter().map(|item| item.at).collect();
        adopt(scan, &order);
        return;
    }
    for (n, item) in winners.iter().enumerate() {
        let other = winners[usize::from(n == 0)].at.file;
        scan.fact(item.at)
            .set(State::Unconfirmed, Reason::RuntimeRequired, Some(other));
    }
    for item in lower {
        scan.fact(item.at).set(
            State::Overridden,
            Reason::HigherPriority,
            Some(winners[0].at.file),
        );
    }
}

/// Uses the last declaration. If it's still unconfirmed, preserves the reason and leaves it
/// uncertain whether lower-priority declarations are overridden.
fn adopt(scan: &mut Discovery<'_>, order: &[Origin]) {
    let Some((&winner, lower)) = order.split_last() else {
        return;
    };
    let fact = scan.fact(winner);
    if fact.state == State::Selected {
        scan.adopt_last(order);
        return;
    }
    let reason = fact.reason;
    for &item in lower {
        if scan.fact(item).state == State::Selected {
            scan.fact(item)
                .set(State::Unconfirmed, reason, Some(winner.file));
        }
    }
}
