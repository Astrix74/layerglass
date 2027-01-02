//! Validates skills, agents and workflows. Only skills and agents compete by name. Higher-priority
//! sources win, and the first match wins within a directory. No order is documented across
//! directory levels in the same scope. See
//! <https://antigravity.google/docs/customization-discovery/> and
//! <https://antigravity.google/docs/subagents/>.
use super::header::{self, Reading};
use super::sources::{Entry, Sources};
use super::standing::Standing;
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{
    Discovery, Fact,
    declarations::{Origin, described},
};
use std::cmp::Reverse;
use std::collections::BTreeMap;

/// Built-in agents whose names are reserved and unavailable to custom agents.
const BUILT_IN: [&str; 4] = ["browser", "image-generator", "research", "self"];

/// A declaration compared with others of the same name.
struct Definition<'a> {
    entry: &'a Entry,
    at: Origin,
}

/// Evaluates each item and then compares items by kind and name.
pub(super) fn apply(scan: &mut Discovery<'_>, sources: &Sources, standing: &Standing) {
    let mut groups: BTreeMap<(Category, String), Vec<Definition<'_>>> = BTreeMap::new();
    for entry in &sources.entries {
        let judged = match entry.kind {
            Category::Skills | Category::Agents => judge(scan, entry),
            Category::Workflows => Some(workflow(entry)),
            _ => continue,
        };
        let Some((name, mut fact)) = judged else {
            continue;
        };
        if matches!(fact.state, State::Selected | State::Unconfirmed) {
            // If the declaration's syntax leaves it unconfirmed, change that conclusion only if
            // it's disabled.
            let own = (fact.state == State::Unconfirmed).then(|| fact.clone());
            standing.apply(&mut fact, sources, entry);
            if let Some(own) = own
                && fact.state != State::Disabled
            {
                fact = own;
            }
        }
        entry.mark(&mut fact);
        // Exclude content filtered out by the manifest, inactive plugins, and aliases from
        // comparison.
        let competes = matches!(fact.state, State::Selected | State::Unconfirmed)
            && entry.kind != Category::Workflows;
        let Some(at) = scan.record(entry.file, fact) else {
            return;
        };
        if competes {
            groups
                .entry((entry.kind, name))
                .or_default()
                .push(Definition { entry, at });
        }
    }
    for group in groups.values_mut() {
        group.sort_by_key(|item| (Reverse(item.entry.tier), item.entry.source));
        compare(scan, group);
    }
}

/// Reads a skill or agent and returns its name and the decision. Registers unusable items here.
fn judge(scan: &mut Discovery<'_>, entry: &Entry) -> Option<(String, Fact)> {
    let file = entry.file;
    if scan.catalog.files[file].problem.is_some() {
        // Report the issue only once when several sources list the same item.
        if scan.catalog.files[file].facts.is_empty() {
            scan.incomplete_source(file);
        }
        return None;
    }
    let shown = entry
        .local
        .file_stem()
        .filter(|_| entry.kind == Category::Agents)
        .or_else(|| entry.local.file_name())
        .map_or_else(
            || scan.catalog.entry_name(file),
            |name| name.to_string_lossy().into_owned(),
        );
    let refuse = |scan: &mut Discovery<'_>, state, reason, line| {
        let mut fact = Fact::new(entry.kind, &shown, state, reason, line);
        entry.mark(&mut fact);
        scan.record(file, fact);
        None
    };
    let header = match header::read(scan, file) {
        Reading::Present(header) => header,
        Reading::Missing => {
            return refuse(scan, State::Invalid, Reason::InvalidDeclaration, Some(1));
        }
        Reading::Invalid(line) => {
            return refuse(scan, State::Invalid, Reason::InvalidDeclaration, Some(line));
        }
        Reading::Unclear => {
            scan.catalog.incomplete = true;
            return refuse(scan, State::Unconfirmed, Reason::IncompleteSource, None);
        }
    };
    let written = header.text("name");
    let description = header.text("description");
    scan.catalog.files[file].description = description.as_deref().and_then(described);
    let agent = entry.kind == Category::Agents;
    if agent && (written.is_none() || description.is_none()) {
        // Agents require both a name and a description.
        return refuse(scan, State::Invalid, Reason::InvalidDeclaration, Some(1));
    }
    let line = header.line("name");
    let mut name = written.unwrap_or_else(|| shown.clone());
    if let Some((plugin, _)) = entry.plugin.as_ref().filter(|_| !agent) {
        // Prefix a plugin skill with the plugin name unless it's already present.
        let prefix = format!("{plugin}:");
        if !name.starts_with(&prefix) {
            name.insert_str(0, &prefix);
        }
    }
    let mut fact = Fact::new(
        entry.kind,
        &name,
        State::Selected,
        Reason::DeclaredHere,
        line,
    );
    let mut fields = Vec::new();
    let (manual, automatic, command) = if agent {
        let manual = header.flag("mainAgent", true, &mut fields);
        let automatic = header.flag("subagent", true, &mut fields);
        (manual, automatic, "/agents".to_owned())
    } else {
        let manual = header
            .flag("disable-slash-command", false, &mut fields)
            .map(|off| !off);
        (manual, Some(true), format!("/{}", fact.key))
    };
    fact.invocation = Some(Box::new(crate::model::Invocation {
        manual,
        command: (manual == Some(true)).then_some(command),
        automatic,
        fields: fields.into_iter().map(str::to_owned).collect(),
    }));
    if agent && BUILT_IN.contains(&name.as_str()) {
        fact.set(State::Overridden, Reason::BuiltInFirst, None);
    } else if description.is_none() {
        // The documentation requires a skill description, but CLI validation only warns when it's
        // missing. Whether the skill loads is unconfirmed.
        fact.set(State::Unconfirmed, Reason::InvalidDeclaration, None);
    }
    Some((name, fact))
}

/// Legacy Markdown workflows are deprecated but can still run as slash commands. The filename
/// supplies the name. See <https://antigravity.google/docs/migration/workflows-to-skills/>.
fn workflow(entry: &Entry) -> (String, Fact) {
    let name = entry.local.file_stem().unwrap_or_default();
    let name = name.to_string_lossy().into_owned();
    let mut fact = Fact::new(
        Category::Workflows,
        &name,
        State::Selected,
        Reason::DeclaredHere,
        None,
    );
    fact.invocation(Some(format!("/{}", fact.key)), Some(true), &[]);
    (name, fact)
}

/// Compares declarations with the same name in `group`, ordered from highest to lowest priority.
/// Sources within a plugin have a fixed order, so each plugin selects one declaration before
/// comparison with other sources.
fn compare(scan: &mut Discovery<'_>, group: &[Definition<'_>]) {
    let mut heads: Vec<&Definition<'_>> = Vec::new();
    for item in group {
        let owner = item.entry.owner();
        match heads
            .iter()
            .find(|head| owner.is_some() && head.entry.owner() == owner)
        {
            Some(head) => {
                let top = scan.fact(head.at).clone();
                yield_to(scan, item.at, head.at, &top);
            }
            None => heads.push(item),
        }
    }
    let Some((winner, rest)) = heads.split_first() else {
        return;
    };
    let top = scan.fact(winner.at).clone();
    let (same, rest): (Vec<&Definition<'_>>, Vec<_>) = rest
        .iter()
        .copied()
        .partition(|item| scan.same_file(item.at.file, winner.at.file));
    for item in rest {
        let tied = item.entry.tier == winner.entry.tier && item.entry.source != winner.entry.source;
        if !tied {
            yield_to(scan, item.at, winner.at, &top);
            continue;
        }
        let unclear = |fact: &mut Fact, other: Origin| {
            fact.against(State::Unconfirmed, Reason::RuntimeRequired, other);
        };
        unclear(scan.fact(item.at), winner.at);
        unclear(scan.fact(winner.at), item.at);
        // Another plugin lists the same file, so its declaration is equally uncertain.
        for twin in &same {
            if scan.fact(twin.at).state == State::Selected {
                unclear(scan.fact(twin.at), item.at);
            }
        }
    }
}

/// The `item` yields to the higher-priority `winner`. The `top` value is the winner's status before
/// comparison with its peers. If the winner is unconfirmed, `item` is too.
fn yield_to(scan: &mut Discovery<'_>, item: Origin, winner: Origin, top: &Fact) {
    let (state, reason) = match top.state {
        State::Selected => (State::Overridden, Reason::HigherPriority),
        _ => (State::Unconfirmed, top.reason),
    };
    scan.fact(item).against(state, reason, winner);
}
