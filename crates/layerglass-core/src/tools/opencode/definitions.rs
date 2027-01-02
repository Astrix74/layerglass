//! Compares skills, commands, and subagents of the same name. Sources follow load order, with later
//! sources taking precedence. Skills and commands are replaced in full. Subagents merge field by
//! field, and `disabled` removes all earlier definitions. See
//! <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/plugin/agent.ts>,
//! along with command.ts and skill.ts in the same directory.
use super::{
    extensions::Entry,
    fields::{markdown, valid},
    invocation::{self, AgentAccess},
};
use crate::model::{
    ReferenceProblem,
    declaration::{Category, Reason, State},
};
use crate::sources::{
    Discovery, Fact,
    declarations::{Origin, described},
    json::Document,
};
use serde_json::Value;
use std::collections::BTreeMap;

/// Keys that declare commands and subagents in settings files, listed by kind, key name, and
/// disable field. Newer keys come last and replace items of the same name under older keys in the
/// same file.
/// <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/normalize.ts>
const KEYS: [(Category, &str, &str); 5] = [
    (Category::Commands, "command", ""),
    (Category::Commands, "commands", ""),
    (Category::Agents, "agent", "disable"),
    (Category::Agents, "mode", "disable"),
    (Category::Agents, "agents", "disabled"),
];

/// Load order by source registration ID, then by full path within each source.
type Order = (usize, String);

/// A declaration that can take effect.
struct Definition {
    /// Load order.
    order: Order,
    at: Origin,
    /// Whether this declaration removes earlier subagents of the same name.
    removes: bool,
    access: AgentAccess,
}

/// An unread source that could affect which definitions of the same name take effect.
struct Gap {
    /// Load order. A gap affects earlier declarations, but an unreadable settings file can affect
    /// skills at any position.
    order: Order,
    /// The affected kind. Left unset for settings files because they can declare any kind.
    kind: Option<Category>,
    /// The affected ID. Left unset when the names in the source are unknown.
    id: Option<String>,
    file: usize,
}

/// All named declarations collected in one scan.
#[derive(Default)]
pub(super) struct Definitions {
    groups: BTreeMap<(Category, String), Vec<Definition>>,
    /// Unreadable sources.
    gaps: Vec<Gap>,
    titles: Vec<(Order, Origin, bool)>,
}

impl Definitions {
    /// `small_model` has the lowest priority among title models in this file.
    pub(super) fn small_model(&mut self, scan: &mut Discovery<'_>, doc: &Document, at: Origin) {
        if ["mode", "agents"].iter().any(|key| {
            doc.data
                .get(*key)
                .and_then(|v| v.get("title"))
                .is_some_and(|v| valid(Category::Agents, key, v))
        }) {
            scan.fact(at)
                .set(State::Overridden, Reason::HigherPriority, Some(at.file));
        } else {
            self.titles.push(((at.file, String::new()), at, true));
        }
    }

    /// Records an unreadable settings file that could declare any command, subagent, or skill
    /// directory.
    pub(super) fn unread_settings(&mut self, file: usize) {
        self.gaps.push(Gap {
            order: (file, String::new()),
            kind: None,
            id: None,
            file,
        });
    }

    /// Commands and subagents from a settings file. OpenCode discards individual items of the wrong
    /// type without affecting declarations of the same name from other sources.
    pub(super) fn settings(&mut self, scan: &mut Discovery<'_>, file: usize, doc: &Document) {
        for (n, (kind, key, disable)) in KEYS.into_iter().enumerate() {
            let Some(value) = doc.data.get(key) else {
                continue;
            };
            let Some(entries) = value.as_object() else {
                let location = doc.at(&[key]);
                scan.record(
                    file,
                    Fact::new(
                        kind,
                        key,
                        State::Invalid,
                        Reason::InvalidDeclaration,
                        location,
                    ),
                );
                continue;
            };
            for (id, node) in entries {
                let location = doc.at(&[key, id]);
                let mut fact = Fact::new(kind, id, State::Selected, Reason::DeclaredHere, location);
                fact.description = node
                    .get("description")
                    .and_then(Value::as_str)
                    .and_then(described);
                let replaced = KEYS[n + 1..].iter().any(|(other, key, _)| {
                    *other == kind
                        && doc
                            .data
                            .get(key)
                            .and_then(|entries| entries.get(id))
                            .is_some_and(|node| valid(kind, key, node))
                });
                if !valid(kind, key, node) {
                    fact.set(State::Invalid, Reason::InvalidDeclaration, None);
                } else if replaced {
                    fact.set(State::Overridden, Reason::HigherPriority, Some(file));
                }
                let access = invocation::read(&mut fact, node, key == "mode");
                let applies = fact.state == State::Selected;
                let Some(at) = scan.record(file, fact) else {
                    self.unread_settings(file);
                    return;
                };
                if applies {
                    let removes = node.get(disable) == Some(&Value::Bool(true));
                    if kind == Category::Agents
                        && id == "title"
                        && (removes || node.get("model").is_some_and(super::values::model))
                    {
                        self.titles.push(((file, String::new()), at, false));
                    }
                    self.add(kind, id, (file, String::new()), at, removes, access);
                }
            }
        }
    }

    /// A Markdown extension. For unreadable files, records a gap under the ID derived from the
    /// path.
    pub(super) fn markdown(&mut self, scan: &mut Discovery<'_>, entry: &Entry) {
        let file = entry.file;
        let kind = scan.catalog.files[file].kind;
        let order = (
            entry.source,
            scan.catalog.paths[file].to_string_lossy().into_owned(),
        );
        let gap = Gap {
            order: order.clone(),
            kind: Some(kind),
            id: entry.id.clone(),
            file,
        };
        if let Some(problem) = scan.catalog.files[file].problem {
            // OpenCode ignores broken symbolic links, so they don't affect definitions of the same
            // name.
            if problem != ReferenceProblem::BrokenLink {
                self.gaps.push(gap);
            }
            return;
        }
        let Some(mut id) = entry.id.clone() else {
            return;
        };
        let mut fact = Fact::new(kind, &id, State::Selected, Reason::DeclaredHere, None);
        let size = scan.catalog.registry[file]
            .as_ref()
            .map_or(0, |reg| reg.stamp.size);
        // Commands can have empty bodies. Empty skill and subagent files don't load.
        if size == 0 && kind != Category::Commands {
            fact.set(State::Invalid, Reason::InvalidDeclaration, None);
            scan.record(file, fact);
            return;
        }
        let Some(front) = scan.front_matter(file).filter(|front| !front.unclosed) else {
            // OpenCode retries with a more permissive front matter parser. Layerglass can't
            // determine the outcome here.
            fact.set(State::Unconfirmed, Reason::UnsupportedFormat, None);
            scan.record(file, fact);
            self.gaps.push(gap);
            return;
        };
        let mut fields = front
            .node
            .as_ref()
            .map(crate::sources::json::into_value)
            .unwrap_or_else(|| Value::Object(Default::default()));
        if kind == Category::Agents
            && let Some(name) = fields.get("name").and_then(Value::as_str)
        {
            id = name.to_owned();
            fact = Fact::new(
                kind,
                &id,
                State::Selected,
                Reason::DeclaredHere,
                front.line("name"),
            );
        }
        let key = markdown(kind, &mut fields);
        if !valid(kind, key, &fields) {
            fact.set(State::Invalid, Reason::InvalidDeclaration, None);
            scan.record(file, fact);
            return;
        }
        let access = invocation::read(&mut fact, &fields, entry.primary);
        let switch = if key == "agents" {
            "disabled"
        } else {
            "disable"
        };
        let removes = kind == Category::Agents && fields.get(switch) == Some(&Value::Bool(true));
        if let Some(at) = scan.record(file, fact) {
            if kind == Category::Agents
                && id == "title"
                && (removes || fields.get("model").is_some_and(super::values::model))
            {
                self.titles.push((order.clone(), at, false));
            }
            self.add(kind, &id, order, at, removes, access);
        }
    }

    /// Groups declarations by name.
    fn add(
        &mut self,
        kind: Category,
        id: &str,
        order: Order,
        at: Origin,
        removes: bool,
        access: AgentAccess,
    ) {
        self.groups
            .entry((kind, id.to_owned()))
            .or_default()
            .push(Definition {
                order,
                at,
                removes,
                access,
            });
    }

    /// Records the outcome for each name after registering all sources.
    pub(super) fn finish(mut self, scan: &mut Discovery<'_>) {
        self.titles.sort_by(|a, b| a.0.cmp(&b.0));
        for (i, (order, at, small)) in self.titles.iter().enumerate() {
            if !small {
                continue;
            }
            if let Some((_, next, _)) = self.titles.get(i + 1) {
                scan.fact(*at)
                    .set(State::Overridden, Reason::HigherPriority, Some(next.file));
            } else if let Some(gap) = self.gaps.iter().find(|gap| {
                gap.order > *order
                    && gap.kind.is_none_or(|k| k == Category::Agents)
                    && gap.id.as_deref().is_none_or(|id| id == "title")
            }) {
                scan.fact(*at)
                    .set(State::Unconfirmed, Reason::IncompleteSource, Some(gap.file));
            } else if i > 0 {
                scan.fact(*at).set(
                    State::Selected,
                    Reason::HigherPriority,
                    Some(self.titles[i - 1].1.file),
                );
            }
        }
        for ((kind, id), mut group) in std::mem::take(&mut self.groups) {
            group.sort_by(|a, b| a.order.cmp(&b.order));
            let gaps: Vec<_> = self
                .gaps
                .iter()
                .filter(|gap| {
                    gap.kind.is_none_or(|other| other == kind)
                        && gap.id.as_ref().is_none_or(|other| *other == id)
                })
                .collect();
            if kind == Category::Agents {
                merge(scan, &group);
            } else {
                // For skills and commands, only the last definition loaded takes effect.
                let order: Vec<_> = group.iter().map(|item| item.at).collect();
                scan.adopt_last(&order);
            }
            for item in &group {
                // Once a confirmed higher-priority declaration overrides this one, an unread source
                // can't restore it.
                let state = scan.fact(item.at).state;
                // Skill directories declared in settings files load after all other skill sources.
                // An unreadable settings file can therefore affect skills regardless of its own
                // load order.
                let after = |gap: &&&Gap| {
                    gap.order > item.order || gap.kind.is_none() && kind == Category::Skills
                };
                if let Some(gap) = gaps.iter().find(after)
                    && matches!(state, State::Selected | State::Disabled)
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
}

/// Merges subagent declarations field by field after the last disable directive. A later
/// declaration recreates the subagent.
fn merge(scan: &mut Discovery<'_>, group: &[Definition]) {
    let mut live = group;
    if let Some(at) = group.iter().rposition(|item| item.removes) {
        let (before, rest) = group.split_at(at);
        let removal = &rest[0];
        live = &rest[1..];
        for item in before {
            scan.fact(item.at).set(
                State::Overridden,
                Reason::HigherPriority,
                Some(removal.at.file),
            );
        }
        match live.first() {
            Some(next) => scan.fact(removal.at).set(
                State::Overridden,
                Reason::HigherPriority,
                Some(next.at.file),
            ),
            None => scan
                .fact(removal.at)
                .set(State::Disabled, Reason::DeclaredHere, None),
        }
    }
    let mut access = AgentAccess::default();
    for item in live {
        access.merge(item.access);
    }
    for item in live {
        access.apply(scan.fact(item.at), live.len() == group.len());
    }
    if live.len() < 2 {
        return;
    }
    for (n, item) in live.iter().enumerate() {
        // Link each declaration to the next and the last one back to its predecessor.
        let other = live.get(n + 1).unwrap_or(&live[live.len() - 2]);
        scan.fact(item.at)
            .set(State::Selected, Reason::Merged, Some(other.at.file));
    }
}
