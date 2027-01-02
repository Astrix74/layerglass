//! Determines which agent settings override others.
use super::Layer;
use super::keys::retired;
use crate::model::declaration::{Reason, State};
use crate::sources::json::pointer;
use crate::tools::openclaw::{includes::Config, plugins::Verdict};
use serde_json::{Map, Value};

/// Keys controlled by `agents.defaults` when it specifies settings with the same names.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/agent-settings.ts#L8>
const CONTROLLED: [[&str; 2]; 2] = [
    ["compaction", "enabled"],
    ["compaction", "keepRecentTokens"],
];

/// The settings layers used by one agent.
pub(super) struct Stack<'a> {
    pub(super) layers: &'a [Layer],
    /// Layers in merge order.
    pub(super) order: Vec<usize>,
    /// Plugin bundles merge separately first, so null values can delete only keys supplied by other
    /// bundles.
    /// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/agent-project-settings-snapshot.ts#L64-L101>
    pub(super) bundles: std::ops::Range<usize>,
    pub(super) bundle: Value,
    /// Project settings excluded by the main configuration and the file that specifies the
    /// exclusion.
    pub(super) ignored: Option<(usize, usize)>,
    /// The file containing a retired key.
    pub(super) refused: Option<usize>,
    /// The file that explains why a settings layer couldn't be read.
    pub(super) unknown: Option<Option<usize>>,
}

impl Stack<'_> {
    /// The outcome of one key for this agent. Absent if the agent doesn't use this settings layer.
    pub(super) fn verdict(
        &self,
        layer: usize,
        path: &[String],
        config: &Config,
    ) -> Option<Verdict> {
        let place = self.order.iter().rposition(|&n| n == layer);
        let ignored = self.ignored.filter(|&(n, _)| n == layer);
        if place.is_none() && ignored.is_none() {
            return None;
        }
        if let Some(file) = self.refused {
            let own = retired(&self.layers[layer].data).any(|key| key == pointer(path));
            return Some(if own {
                (State::Invalid, Reason::InvalidDeclaration, None)
            } else {
                (State::Disabled, Reason::InvalidSibling, Some(file))
            });
        }
        if place.is_none()
            && let Some((_, file)) = ignored
        {
            return Some((State::Disabled, Reason::SwitchedOff, Some(file)));
        }
        let place = place?;
        let value = self.layers[layer].data.pointer(&pointer(path))?;
        let in_bundle = self.bundles.contains(&place);
        let effect = |&n: &usize| {
            if n == layer {
                return None;
            }
            let other_bundle = self.order[self.bundles.clone()].contains(&n);
            if in_bundle != other_bundle {
                effect(path, value, &self.bundle)?;
                if (in_bundle && value.is_null())
                    || (other_bundle
                        && self.layers[n]
                            .data
                            .pointer(&pointer(path))
                            .is_some_and(Value::is_null))
                {
                    return None;
                }
            }
            Some((
                effect(path, value, &self.layers[n].data)?,
                self.layers[n].file,
            ))
        };
        let (earlier, later) = (&self.order[..place], &self.order[place + 1..]);
        let replaced = later
            .iter()
            .rev()
            .filter_map(effect)
            .find(|(reason, _)| *reason == Reason::HigherPriority)
            .map(|(_, file)| file)
            .or_else(|| controlled(path, config));
        if let Some(file) = replaced {
            return Some((State::Overridden, Reason::HigherPriority, Some(file)));
        }
        if let Some(file) = self.unknown {
            return Some((State::Unconfirmed, Reason::IncompleteSource, file));
        }
        let near = later
            .iter()
            .find_map(effect)
            .or_else(|| earlier.iter().rev().find_map(effect));
        if in_bundle && value.is_null() && near.is_none() {
            return Some((State::Disabled, Reason::DeclaredHere, None));
        }
        Some(match near {
            Some((reason, file)) => (State::Selected, reason, Some(file)),
            None => (State::Selected, Reason::DeclaredHere, None),
        })
    }
}

/// The location in the main configuration that overrides this key.
fn controlled(path: &[String], config: &Config) -> Option<usize> {
    let [section, key] = CONTROLLED.into_iter().find(|names| path == names)?;
    let node = config.root.at(&["agents", "defaults", section, key])?;
    Some(node.place.file)
}

/// How another settings layer affects this key. Objects merge. For other values, the later layer
/// wins. Returns no result if the other layer omits the key.
fn effect(path: &[String], value: &Value, other: &Value) -> Option<Reason> {
    let mut node = other;
    for key in path {
        match node {
            Value::Object(members) => node = members.get(key)?,
            _ => return Some(Reason::HigherPriority),
        }
    }
    Some(if value.is_object() && node.is_object() {
        Reason::Merged
    } else {
        Reason::HigherPriority
    })
}

/// Merges a later settings layer into the current one. Objects merge field by field, lists and
/// scalar values replace earlier values in full, and null deletes existing content.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/merge-patch.ts>
pub(super) fn patch(base: &mut Value, over: &Value) {
    let Value::Object(over) = over else {
        *base = over.clone();
        return;
    };
    if !base.is_object() {
        *base = Value::Object(Map::new());
    }
    let Some(members) = base.as_object_mut() else {
        return;
    };
    for (key, value) in over {
        if value.is_null() {
            members.remove(key);
        } else {
            patch(members.entry(key).or_insert(Value::Null), value);
        }
    }
}

/// Combines the outcomes for one key across agents. The result is uncertain if some agents use the
/// key and others don't.
pub(super) fn combine(verdicts: &[Verdict]) -> Option<Verdict> {
    let first = *verdicts.first()?;
    let used = |verdict: &&Verdict| verdict.0 == State::Selected;
    if !verdicts.iter().any(|verdict| used(&verdict)) {
        return Some(first);
    }
    Some(match verdicts.iter().find(|verdict| !used(verdict)) {
        Some(other) => (State::Unconfirmed, Reason::RuntimeRequired, other.2),
        None => first,
    })
}
