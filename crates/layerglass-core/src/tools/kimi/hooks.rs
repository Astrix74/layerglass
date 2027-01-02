//! Lists hooks from `config.toml` and plugin manifests. A single invalid hook in `config.toml`
//! prevents the entire group from running. In a plugin, Kimi skips only the invalid hook.
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/externalHooks/hookConfig.ts>
use super::configs::Configs;
use super::plugins::{Plugin, Plugins};
use super::policy::Policy;
use super::schema::HOOK;
use super::toml;
use crate::format::shape::fits;
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{At, Discovery, Fact};
use serde_json::Value;

const HOOKS: &str = "hooks";

/// Registers `[[hooks]]` entries. A `[hooks]` table is also invalid.
pub(super) fn apply(scan: &mut Discovery<'_>, configs: &Configs, policy: &Policy) {
    let mut previous = Vec::new();
    for config in &configs.layers {
        let mut current = Vec::new();
        let Some(value) = config.doc.data.get(HOOKS) else {
            continue;
        };
        let broken = config.broken.get(HOOKS);
        let Some(items) = value.as_array() else {
            let location = toml::at(&config.doc, &[HOOKS]);
            let fact = Fact::new(
                Category::Hooks,
                HOOKS,
                State::Invalid,
                Reason::InvalidDeclaration,
                location,
            );
            scan.record(config.file, fact);
            continue;
        };
        for (n, hook) in items.iter().enumerate() {
            let n = n.to_string();
            let event = hook.get("event").and_then(Value::as_str);
            let (state, reason) = match broken {
                Some(_) if !fits(hook, &HOOK, &mut Vec::new()) => {
                    (State::Invalid, Reason::InvalidDeclaration)
                }
                Some(_) => (State::Disabled, Reason::InvalidSibling),
                None => (State::Selected, Reason::DeclaredHere),
            };
            // Point to the invalid field or to the start of the entry if the field is missing.
            let location = broken
                .filter(|path| path.get(1) == Some(&n))
                .map_or(At::File, |path| toml::at(&config.doc, path))
                .or_else(|| toml::at(&config.doc, &[HOOKS, &n]));
            let mut fact = Fact::new(
                Category::Hooks,
                event.unwrap_or(HOOKS),
                state,
                reason,
                location,
            );
            if state == State::Selected && !policy.hook(event.unwrap_or_default(), config.managed) {
                fact.set(State::Disabled, Reason::SwitchedOff, policy.file());
            }
            let active = fact.state == State::Selected;
            if let Some(at) = scan.record(config.file, fact)
                && active
            {
                current.push(at);
            }
        }
        if !current.is_empty() {
            super::settings::merge(scan, &previous, &current);
            previous = current;
        }
    }
}

/// Registers hooks from plugin manifests. Hooks don't run if the plugin is disabled or the user
/// hasn't allowed it to run local programs.
pub(super) fn plugins(scan: &mut Discovery<'_>, plugins: &Plugins, policy: &Policy) {
    for plugin in &plugins.list {
        let Some((doc, hooks)) = plugin
            .manifest
            .as_ref()
            .and_then(|doc| Some((doc, doc.data.get(HOOKS)?)))
        else {
            continue;
        };
        let Some(items) = hooks.as_array() else {
            let location = doc.at(&[HOOKS]);
            let (state, reason) = (State::Invalid, Reason::InvalidDeclaration);
            let fact = Fact::new(Category::Hooks, HOOKS, state, reason, location);
            scan.record(plugin.file, fact);
            continue;
        };
        for (n, hook) in items.iter().enumerate() {
            let fact = from_plugin(hook, plugin, policy, doc.at(&[HOOKS, &n.to_string()]));
            scan.record(plugin.file, fact);
        }
    }
}

/// Evaluates one plugin hook.
fn from_plugin(hook: &Value, plugin: &Plugin, policy: &Policy, location: At) -> Fact {
    let event = hook.get("event").and_then(Value::as_str);
    let mut fact = Fact::new(
        Category::Hooks,
        event.unwrap_or(HOOKS),
        State::Selected,
        Reason::DeclaredHere,
        location,
    );
    if !fits(hook, &HOOK, &mut Vec::new()) {
        fact.set(State::Invalid, Reason::InvalidDeclaration, None);
    } else if let Some((state, reason, related)) = plugin.closed {
        fact.set(state, reason, related);
    } else if !policy.hook(event.unwrap_or_default(), plugin.managed) {
        fact.set(State::Disabled, Reason::SwitchedOff, policy.file());
    }
    fact
}
