//! Personal and trusted project configurations append actions in source order. Enabled plugins can
//! also turn on personal hooks.
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/shared/src/workspace-hook-config.ts>
mod provided;
mod schema;

use super::configs::{Config, Place, switch};
use super::plugins::{Plugins, Verdict, location};
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{
    Discovery, Fact,
    json::{Document, pointer},
};
pub(super) use schema::HOOKS;
use serde_json::Value;

const ENABLED: &str = "/hooks/enabled";
const HERE: Verdict = (State::Selected, Reason::DeclaredHere, None);
const INVALID: Verdict = (State::Invalid, Reason::InvalidDeclaration, None);
const SIBLING: Verdict = (State::Disabled, Reason::InvalidSibling, None);

/// Identifies sources that can enable hooks, then evaluates actions using each configuration's own
/// switches and trust requirements.
pub(super) fn apply(scan: &mut Discovery<'_>, configs: &[&Config], plugins: &Plugins) {
    let by_plugin = provided::apply(scan, plugins);
    let opened = |personal: bool| {
        configs
            .iter()
            .filter(|config| (config.place == Place::Personal) == personal)
            .find(|config| config.used().and_then(|doc| switch(doc, ENABLED)) == Some(true))
            .map(|config| config.file)
    };
    let by_personal = opened(true);
    let by_project = opened(false);
    let unread = configs
        .iter()
        .find(|config| config.unknown())
        .map(|config| config.file)
        .or(plugins.unread);
    for config in configs {
        let Some(doc) = config.parsed() else { continue };
        let Some(events) = doc.data.pointer("/hooks/events").and_then(Value::as_object) else {
            continue;
        };
        let personal = config.place == Place::Personal;
        let verdict = if config.used().is_none() {
            SIBLING
        } else if switch(doc, ENABLED) == Some(false) {
            (State::Disabled, Reason::SwitchedOff, Some(config.file))
        } else if !personal && by_personal.or(by_project).is_some() {
            (State::Unconfirmed, Reason::TrustRequired, None)
        } else if by_personal.is_some() {
            HERE
        } else if let Some(file) = by_plugin.filter(|_| personal) {
            (State::Selected, Reason::DeclaredHere, Some(file))
        } else if let Some(file) = by_project {
            (State::Unconfirmed, Reason::TrustRequired, Some(file))
        } else if let Some(file) = unread {
            (State::Unconfirmed, Reason::IncompleteSource, Some(file))
        } else {
            (State::Disabled, Reason::SwitchedOff, None)
        };
        let source = Source {
            file: config.file,
            doc,
            plugin: false,
            verdict,
        };
        for (event, groups) in events {
            source.event(scan, event, groups, &pointer(&["hooks", "events", event]));
        }
    }
}

/// A hook declaration. The file-level result applies after individual actions pass validation.
struct Source<'a> {
    file: usize,
    doc: &'a Document,
    plugin: bool,
    verdict: Verdict,
}

impl Source<'_> {
    /// Groups for the same event don't override one another. Plugins skip unsupported events, but
    /// an unsupported event invalidates an entire configuration file.
    fn event(&self, scan: &mut Discovery<'_>, event: &str, groups: &Value, at: &str) -> bool {
        let supported = schema::event(event);
        let invalid = if !supported && self.plugin {
            (State::Disabled, Reason::NotRead, None)
        } else {
            INVALID
        };
        let Some(groups) = groups.as_array() else {
            self.empty(scan, event, at, invalid);
            return false;
        };
        if groups.is_empty() && !supported {
            self.empty(scan, event, at, invalid);
        }
        let mut valid = false;
        for (index, group) in groups.iter().enumerate() {
            let group_at = format!("{at}/{index}");
            let Some(actions) = group
                .get("hooks")
                .and_then(Value::as_array)
                .filter(|a| !a.is_empty())
            else {
                self.empty(scan, event, &group_at, invalid);
                continue;
            };
            let accepted = supported && schema::group(group, self.plugin);
            let correct: Vec<_> = actions
                .iter()
                .map(|action| schema::valid(action, self.plugin))
                .collect();
            let intact = correct.iter().all(|ok| *ok);
            valid |= accepted && intact;
            for (n, (action, ok)) in actions.iter().zip(correct).enumerate() {
                let verdict = if !accepted || !ok {
                    invalid
                } else if !intact || self.verdict.1 == Reason::InvalidSibling {
                    SIBLING
                } else if action.get("enabled") == Some(&Value::Bool(false)) {
                    (State::Disabled, Reason::DeclaredHere, None)
                } else {
                    self.verdict
                };
                let at = format!("{group_at}/hooks/{n}");
                let fact = self.fact(event, &at, verdict);
                if scan.record(self.file, fact).is_none() {
                    return valid;
                }
            }
        }
        valid
    }

    /// Identifies the invalid event and group when there's no action to point to.
    fn empty(&self, scan: &mut Discovery<'_>, event: &str, at: &str, verdict: Verdict) {
        let name = if self.plugin {
            event.to_owned()
        } else {
            format!("hooks.events.{event}")
        };
        scan.record(self.file, self.fact(&name, at, verdict));
    }

    /// Registers each action at its original location and preserves the relationships among
    /// switches, trust, and sources.
    fn fact(&self, name: &str, at: &str, (state, reason, related): Verdict) -> Fact {
        let mut fact = Fact::new(Category::Hooks, name, state, reason, location(self.doc, at));
        fact.related = related.map(|file| file as u32);
        fact
    }
}
