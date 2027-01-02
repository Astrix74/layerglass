//! Compares configurations separately by skill path, command path, plugin ID, and hook setting.
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/config/config-merger.ts>
use super::super::{plugins, schema};
use crate::model::declaration::{Reason, State};
use crate::sources::{Discovery, declarations::Origin};
use std::collections::HashMap;

/// Declarations for each key in source order. The singular and plural skill keys are compared by
/// the same file path.
#[derive(Default)]
pub(super) struct Priority {
    by_key: HashMap<String, Vec<Origin>>,
    hook_switch: Option<Origin>,
}

impl Priority {
    /// An unreadable file affects only keys a project can override. A later explicit value still
    /// determines which declaration takes precedence.
    pub(super) fn unread(&self, scan: &mut Discovery<'_>, file: usize) {
        for (key, rows) in &self.by_key {
            if !key.starts_with("plugins.options.")
                && let Some(&at) = rows.last()
            {
                scan.fact(at)
                    .set(State::Unconfirmed, Reason::IncompleteSource, Some(file));
            }
        }
    }

    /// Points each overridden declaration to the file that ultimately takes precedence. When all
    /// plugins are disabled, even the highest-priority switches for individual plugins have no
    /// effect.
    pub(super) fn finish(self, scan: &mut Discovery<'_>, closed: Option<usize>) {
        for (key, entries) in self.by_key {
            let Some((&winner, lower)) = entries.split_last() else {
                continue;
            };
            for &at in lower {
                scan.fact(at)
                    .set(State::Overridden, Reason::HigherPriority, Some(winner.file));
            }
            let fact = scan.fact(winner);
            if key.starts_with("plugins.") && closed.is_some() {
                fact.set(State::Disabled, Reason::SwitchedOff, closed);
            } else if fact.state == State::Selected
                && let Some(previous) = lower.last()
            {
                fact.set(State::Selected, Reason::HigherPriority, Some(previous.file));
            }
        }
    }

    /// Merges `hooks.enabled` across files. Later declarations replace earlier ones for other keys.
    /// Within a file, `skills` overrides `skill` and current plugin IDs override old IDs.
    pub(super) fn record(&mut self, scan: &mut Discovery<'_>, at: Origin, path: &[&str]) {
        if path == ["hooks", "enabled"] {
            if let Some(prev) = self.hook_switch.replace(at) {
                scan.fact(prev)
                    .set(State::Selected, Reason::Merged, Some(at.file));
                scan.fact(at)
                    .set(State::Selected, Reason::Merged, Some(prev.file));
            }
            return;
        }
        let key = match path {
            ["skills" | "skill", name] if schema::absolute(name) => format!("skill.{name}"),
            ["command", name] => format!("command.{name}"),
            ["plugins", section @ ("enabledPlugins" | "options"), id] => {
                format!("plugins.{section}.{}", plugins::current(id))
            }
            ["hooks", "timeoutMs" | "maxOutputBytes"] => path.join("."),
            _ => return,
        };
        let entries = self.by_key.entry(key).or_default();
        let older =
            path[0] == "skill" || matches!(path, ["plugins", _, id] if plugins::current(id) != *id);
        if older && entries.last().is_some_and(|prev| prev.file == at.file) {
            entries.insert(entries.len() - 1, at);
        } else {
            entries.push(at);
        }
    }
}
