//! Each name in `hooks.json` maps to a group of events. Hooks from all files run. See
//! <https://antigravity.google/docs/hooks/>.
use super::sources::Sources;
use super::standing::Standing;
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{At, Discovery, Fact, json::Document};
use serde_json::Value;

/// Supported events. The second value indicates whether handlers belong to groups with a `matcher`.
const EVENTS: [(&str, bool); 6] = [
    ("SessionStart", false),
    ("PreToolUse", true),
    ("PostToolUse", true),
    ("PreInvocation", false),
    ("PostInvocation", false),
    ("Stop", false),
];

/// The address of the cross-tool plugin specification. Hook files in this format have a different
/// structure.
pub(super) const PORTABLE: &str = "agent-plugins.org";

/// Registers one row per action. If a name has no runnable actions, keeps only the decision for
/// that name.
pub(super) fn apply(scan: &mut Discovery<'_>, sources: &Sources, standing: &Standing) {
    for shared in &sources.hooks {
        let file = shared.file;
        if scan.catalog.files[file].problem.is_some() {
            scan.incomplete_source(file);
            continue;
        }
        let Some(doc) = scan.json(file) else {
            continue;
        };
        let schema = doc.data.get("$schema").and_then(Value::as_str);
        if schema.is_some_and(|schema| schema.contains(PORTABLE)) {
            let name = scan.catalog.entry_name(file);
            let mut fact = Fact::new(
                Category::Hooks,
                &name,
                State::Declared,
                Reason::LoadingNotChecked,
                None,
            );
            standing.document(&mut fact, shared);
            scan.record(file, fact);
            continue;
        }
        for (name, hook) in doc.data.as_object().into_iter().flatten() {
            if name == "$schema" {
                continue;
            }
            let actions = actions(&doc, name, hook);
            let runnable = actions.iter().any(|(_, valid)| *valid);
            let mut fact = Fact::new(
                Category::Hooks,
                name,
                State::Selected,
                Reason::DeclaredHere,
                doc.at(&[name]),
            );
            if hook.get("enabled") == Some(&Value::Bool(false)) {
                fact.set(State::Disabled, Reason::DeclaredHere, None);
            } else if !runnable {
                fact.set(State::Invalid, Reason::InvalidDeclaration, None);
            } else {
                standing.document(&mut fact, shared);
            }
            if !runnable {
                if scan.record(file, fact).is_none() {
                    return;
                }
                continue;
            }
            for (at, valid) in actions {
                let mut action = fact.clone();
                action.at = at;
                if !valid {
                    action.set(State::Invalid, Reason::InvalidDeclaration, None);
                }
                if scan.record(file, action).is_none() {
                    return;
                }
            }
        }
    }
}

/// Tool events list actions by matcher group. Other events list actions directly.
fn actions(doc: &Document, name: &str, hook: &Value) -> Vec<(At, bool)> {
    let mut actions = Vec::new();
    for (event, grouped) in EVENTS {
        let Some(items) = hook.get(event).and_then(Value::as_array) else {
            continue;
        };
        for (i, item) in items.iter().enumerate() {
            let i = i.to_string();
            if grouped {
                if let Some(list) = item.get("hooks").and_then(Value::as_array) {
                    for (j, action) in list.iter().enumerate() {
                        let at = doc.at(&[name, event, &i, "hooks", &j.to_string()]);
                        actions.push((at, runs(action)));
                    }
                }
            } else {
                actions.push((doc.at(&[name, event, &i]), runs(item)));
            }
        }
    }
    actions
}

/// Supports only commands and treats an omitted type as a command. See
/// <https://antigravity.google/docs/hooks/#hook-handler-configuration>.
fn runs(action: &Value) -> bool {
    action
        .get("command")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.trim().is_empty())
        && action.get("type").is_none_or(|kind| kind == "command")
}
