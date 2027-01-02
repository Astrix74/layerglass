//! Checks skill and agent validity and enabled state, then resolves name collisions. Both use whole
//! definitions without merging fields. Within a layer, the first definition loaded wins. Higher
//! layers take precedence over lower ones. A disabled skill gives way to a skill with the same name
//! in a lower layer. Replacing a built-in agent requires an explicit `override: true`. Plugin IDs
//! prefix skill names but not agent names. Content from disabled plugins stays out of the
//! comparison. For skills, see
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/skill/catalog/registry.ts>.
//! For agents, see
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/session/sessionAgentProfileCatalog/sessionAgentProfileCatalogService.ts>.
use super::configs::Configs;
use super::extensions::{Entry, Extensions, Gap, Order};
use super::header::{self, Reading};
use super::plugins::{Plugin, Plugins};
use super::switches::Switches;
use crate::model::{
    ReferenceProblem,
    declaration::{Category, Reason, State},
};
use crate::sources::{Discovery, Fact, declarations::Origin};
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// Kimi's built-in agents.
/// <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/app/agentProfileCatalog/contribution.ts>
const BUILT_IN_AGENTS: [&str; 4] = ["agent", "coder", "explore", "plan"];

/// A declaration compared with others of the same name.
struct Definition {
    at: Origin,
    /// Layer rank. Higher values take precedence.
    rank: u8,
    /// Order within a layer. Lower values take precedence.
    order: Order,
    name: String,
    /// A plugin skill's name without the plugin ID. Switches can use this form.
    bare: Option<String>,
    /// Whether the agent explicitly allows replacing a built-in agent with the same name.
    replaces: bool,
}

/// Evaluates each file in turn, then compares definitions by category and name.
pub(super) fn apply(
    scan: &mut Discovery<'_>,
    extensions: Extensions,
    configs: &Configs,
    plugins: &Plugins,
) {
    let workspaces: HashMap<_, _> = extensions
        .workspaces()
        .map(|(n, root)| (n, root.to_owned()))
        .collect();
    let Extensions {
        entries, mut gaps, ..
    } = extensions;
    let mut groups: BTreeMap<(Category, String), Vec<Definition>> = BTreeMap::new();
    // Keep each skill directory's full name as the required prefix for its child skills.
    let mut packages: HashMap<PathBuf, String> = HashMap::new();
    for entry in &entries {
        let kind = scan.catalog.files[entry.file].kind;
        let plugin = entry.plugin.map(|n| &plugins.list[n]);
        let Some(definition) = read(scan, entry, plugin, &entries, &mut packages, &mut gaps) else {
            continue;
        };
        // Skill names are case-insensitive.
        let key = match kind {
            Category::Skills => definition.name.to_lowercase(),
            _ => definition.name.clone(),
        };
        groups.entry((kind, key)).or_default().push(definition);
    }
    let switches = Switches::new(configs);
    // A path in a switch may be a registered symbolic link. Resolve it from the registration data
    // without accessing the disk again.
    let real: HashMap<PathBuf, PathBuf> = entries
        .iter()
        .filter_map(|entry| {
            let reg = scan.catalog.registry[entry.file].as_ref()?;
            Some((reg.path.clone(), reg.stamp.real.clone()))
        })
        .collect();
    for ((kind, name), mut group) in groups {
        group.sort_by(|a, b| (Reverse(a.rank), &a.order).cmp(&(Reverse(b.rank), &b.order)));
        choose(scan, kind, &group, &switches, &real, &workspaces);
        for item in &group {
            doubt(scan, kind, &name, item, &gaps, configs.unread);
        }
    }
}

/// Reads a file and registers its declaration. `plugin` is the plugin it belongs to. Returns no
/// result if the declaration doesn't compete with others of the same name.
fn read(
    scan: &mut Discovery<'_>,
    entry: &Entry,
    plugin: Option<&Plugin>,
    entries: &[Entry],
    packages: &mut HashMap<PathBuf, String>,
    gaps: &mut Vec<Gap>,
) -> Option<Definition> {
    let file = entry.file;
    let kind = scan.catalog.files[file].kind;
    let skill_plugin = plugin.filter(|_| kind == Category::Skills);
    let closed = plugin.and_then(|plugin| plugin.closed);
    let id = entry.id.as_ref().map(|id| match skill_plugin {
        Some(plugin) => plugin_name(plugin, id),
        None => id.clone(),
    });
    let mut gap = || {
        // Nothing in a disabled plugin affects the result.
        if closed.is_none() {
            gaps.push(Gap {
                kind,
                id: id.clone(),
                tier: entry.tier,
                order: entry.order.clone(),
                file,
            });
        }
    };
    if let Some(problem) = scan.catalog.files[file].problem {
        scan.incomplete_source(file);
        // Kimi skips broken links, so they don't affect which definition wins.
        if problem != ReferenceProblem::BrokenLink {
            gap();
        }
        return None;
    }
    let shown = id.clone().unwrap_or_else(|| scan.catalog.entry_name(file));
    let path = scan.catalog.paths[file].clone();
    let packaged = path.ends_with("SKILL.md");
    if kind == Category::Skills
        && !packaged
        && let Some(folder) = beside(scan, entry, entries, &path)
    {
        // A skill directory with the same name exists alongside this file, so skip the file.
        let mut fact = Fact::new(
            kind,
            &shown,
            State::Overridden,
            Reason::HigherPriority,
            None,
        );
        fact.related = Some(folder as u32);
        scan.record(file, fact);
        return None;
    }
    let reading = match kind {
        Category::Skills => {
            header::skill(scan, file, packaged, entry.id.as_ref().unwrap_or(&shown))
        }
        _ => header::agent(scan, file, &shown),
    };
    let declared = match reading {
        Reading::Valid(declared) => declared,
        Reading::Invalid(line) => {
            let reason = Reason::InvalidDeclaration;
            scan.record(file, Fact::new(kind, &shown, State::Invalid, reason, line));
            return None;
        }
        Reading::Unclear => {
            scan.catalog.incomplete = true;
            let reason = Reason::IncompleteSource;
            let fact = Fact::new(kind, &shown, State::Unconfirmed, reason, None);
            scan.record(file, fact);
            gap();
            return None;
        }
    };
    let mut name = declared.name;
    let mut child = false;
    if packaged
        && !entry.is_root()
        && let Some(folder) = path.parent()
    {
        (name, child) = qualified(name, folder, packages);
        packages.insert(folder.to_owned(), name.clone());
    }
    let mut bare = None;
    if let Some(plugin) = skill_plugin {
        let full = plugin_name(plugin, &name);
        bare = full.get(plugin.id.len() + 1..).map(str::to_owned);
        name = full;
    }
    let reason = Reason::DeclaredHere;
    let mut fact = Fact::new(kind, &name, State::Selected, reason, declared.line);
    if let Some(skill) = declared.skill {
        skill.apply(&mut fact, child);
    } else if kind == Category::Agents {
        // The caller's `subagents` list determines whether it can delegate to this agent.
        fact.invocation(Some(format!("kimi --agent {}", fact.key)), None, &[]);
    }
    if let Some((state, reason, related)) = closed {
        fact.set(state, reason, related);
        scan.record(file, fact);
        return None;
    }
    Some(Definition {
        at: scan.record(file, fact)?,
        rank: entry.tier.rank(kind),
        order: entry.order.clone(),
        name,
        bare,
        replaces: declared.flag,
    })
}

/// A plugin skill's name with the plugin ID. Adds the ID only if the file doesn't already include
/// it.
fn plugin_name(plugin: &Plugin, name: &str) -> String {
    let prefix = format!("{}:", plugin.id);
    if name.starts_with(&prefix) {
        name.to_owned()
    } else {
        format!("{prefix}{name}")
    }
}

/// The ID of a skill directory with the same name as a standalone skill file.
fn beside(scan: &Discovery<'_>, entry: &Entry, entries: &[Entry], path: &Path) -> Option<usize> {
    let folder = path.with_extension("").join("SKILL.md");
    entries
        .iter()
        .map(|other| other.file)
        .find(|&other| other != entry.file && scan.catalog.paths[other] == folder)
}

/// The full name of a child skill, prefixed with the name of the nearest enclosing skill directory.
/// Avoids adding the prefix twice.
fn qualified(name: String, folder: &Path, packages: &HashMap<PathBuf, String>) -> (String, bool) {
    let parent = folder.ancestors().skip(1).find_map(|dir| packages.get(dir));
    match parent {
        Some(parent) if name != *parent && !name.starts_with(&format!("{parent}.")) => {
            (format!("{parent}.{name}"), true)
        }
        Some(_) => (name, true),
        None => (name, false),
    }
}

/// Chooses among declarations with the same name, starting with the highest priority.
fn choose(
    scan: &mut Discovery<'_>,
    kind: Category,
    group: &[Definition],
    switches: &Switches,
    real: &HashMap<PathBuf, PathBuf>,
    workspaces: &HashMap<usize, PathBuf>,
) {
    let mut used = Vec::new();
    // Keep one project skill per name in each workspace. If it's disabled, the candidate from the
    // next workspace can take its place.
    // <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/skill/catalog/fileSkillDiscovery.ts#L193-L201>
    for tier in group.chunk_by(|a, b| {
        a.rank == b.rank && workspaces.get(&a.order.0) == workspaces.get(&b.order.0)
    }) {
        let first = &tier[0];
        let order: Vec<_> = tier.iter().rev().map(|item| item.at).collect();
        scan.adopt_last(&order);
        let path = &scan.catalog.paths[first.at.file];
        let target = real.get(path).unwrap_or(path);
        let resolve = |entry: &Path| real.get(entry).map(PathBuf::as_path);
        let names = [&first.name, first.bare.as_ref().unwrap_or(&first.name)];
        if kind == Category::Skills
            && switches.off(&names.map(String::as_str), path, target, resolve)
        {
            scan.fact(first.at)
                .set(State::Disabled, Reason::SwitchedOff, switches.file);
        } else if kind == Category::Agents
            && !first.replaces
            && BUILT_IN_AGENTS.contains(&first.name.as_str())
        {
            scan.fact(first.at)
                .set(State::Overridden, Reason::BuiltInFirst, None);
        } else {
            used.push(first.at);
        }
    }
    // When multiple layers have a usable definition, the highest layer wins.
    if used.len() > 1 {
        used.reverse();
        scan.adopt_last(&used);
    }
    // Entry points that lead to the same file share the same result.
    for tier in group.chunk_by(|a, b| a.rank == b.rank) {
        let first = scan.fact(tier[0].at).clone();
        for item in &tier[1..] {
            if scan.same_file(item.at.file, tier[0].at.file) {
                let related = first.related.map(|file| file as usize);
                scan.fact(item.at).set(first.state, first.reason, related);
            }
        }
    }
}

/// The effective definition is uncertain when a higher-priority source can't be read in full. If
/// settings are unreadable, any skill might be disabled.
fn doubt(
    scan: &mut Discovery<'_>,
    kind: Category,
    name: &str,
    item: &Definition,
    gaps: &[Gap],
    unread: Option<usize>,
) {
    if scan.fact(item.at).state != State::Selected {
        return;
    }
    let position = (Reverse(item.rank), &item.order);
    let hidden = gaps.iter().find(|gap| {
        gap.kind == kind
            && gap.file != item.at.file
            && (Reverse(gap.tier.rank(kind)), &gap.order) < position
            && gap.id.as_ref().is_none_or(|id| match kind {
                Category::Skills => id.to_lowercase() == name,
                _ => id == name,
            })
    });
    let source = hidden
        .map(|gap| gap.file)
        .or(unread.filter(|_| kind == Category::Skills));
    if let Some(source) = source {
        scan.fact(item.at)
            .set(State::Unconfirmed, Reason::IncompleteSource, Some(source));
    }
}
