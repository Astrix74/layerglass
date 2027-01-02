//! Checks model lists for the default agent, individual agents and Gateway roles.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/validation-core.ts#L309-L364>
use super::{MAIN, Path, at, is_agent_id, members};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// Model aliases available to each agent. An unexpanded alias could match any reference.
#[derive(Default)]
struct Aliases {
    names: HashSet<String>,
    deferred: bool,
}

impl Aliases {
    /// Collects aliases at this level and checks settings that require a specific model.
    /// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.agent-entry-base.ts#L18-L54>
    fn collect(agent: &Value, path: &[&str], found: &mut Vec<Path>) -> Self {
        let mut aliases = Self::default();
        // <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.agent-model.ts#L4-L11>
        if let Some(model) = agent
            .get("decisionModel")
            .and_then(Value::as_str)
            .map(str::trim)
            && !model.is_empty()
            && !model.contains("${")
            && !provider_model(model)
        {
            found.push(at(&[path, &["decisionModel"]].concat()));
        }
        for (name, model) in members(agent, "/models") {
            if let Some(alias) = model.get("alias").and_then(Value::as_str) {
                aliases.deferred |= alias.contains("${");
                if !alias.trim().is_empty() {
                    aliases.names.insert(alias.trim().to_lowercase());
                }
            }
            let exact = !name.contains('*') && provider_model(name);
            if !exact && model.get("codeMode").is_some() {
                found.push(at(&[path, &["models", name, "codeMode"]].concat()));
            }
            if let Some(runtimes) = model.get("pickerRuntimes").and_then(Value::as_array)
                && (!exact
                    || runtimes.iter().filter_map(Value::as_str).any(|runtime| {
                        let id = runtime.trim();
                        !id.contains("${")
                            && (matches!(id, "auto" | "default")
                                || !id.starts_with(|c: char| c.is_ascii_lowercase())
                                || !id.bytes().all(|c| {
                                    c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-'
                                }))
                    }))
            {
                found.push(at(&[path, &["models", name, "pickerRuntimes"]].concat()));
            }
        }
        aliases
    }

    /// Both agent and default aliases are valid. The same rule applies to role deny lists.
    fn validate(&self, local: &Self, list: &Value, path: &[&str], found: &mut Vec<Path>) {
        let Some(refs) = list.as_array() else { return };
        for (index, value) in refs.iter().enumerate() {
            let Some(raw) = value.as_str() else { continue };
            let name = raw.trim().to_lowercase();
            if name.contains("${")
                || matches!(name.as_str(), "openrouter:auto" | "openrouter:free")
                || self.names.contains(&name)
                || local.names.contains(&name)
                || (!name.is_empty() && (self.deferred || local.deferred))
                || valid_ref(&name)
            {
                continue;
            }
            let mut issue = at(path);
            issue.push(index.to_string());
            found.push(issue);
        }
    }
}

/// A model reference needs text on both sides of the first slash.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/packages/model-catalog-core/src/model-catalog-refs.ts#L49-L69>
fn provider_model(name: &str) -> bool {
    name.split_once('/')
        .is_some_and(|(provider, model)| !provider.trim().is_empty() && !model.trim().is_empty())
}

/// A reference needs a provider and a model. An asterisk can appear only at the end, after the
/// slash, a namespace, or a model name prefix.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/model-policy-ref.ts#L6-L72>
fn valid_ref(name: &str) -> bool {
    let segment = |s: &str| {
        !s.is_empty()
            && !s
                .chars()
                .any(|c| c == '*' || c.is_whitespace() || c.is_ascii_control())
    };
    if let Some(prefix) = name.strip_suffix('*') {
        let Some((parents, tail)) = prefix.rsplit_once('/') else {
            return false;
        };
        let tail = tail.trim_start();
        return parents.split('/').all(|part| segment(part.trim()))
            && (tail.is_empty() || segment(tail));
    }
    name.split_once('/').is_some_and(|(provider, model)| {
        segment(provider.trim()) && model.trim().split('/').all(segment)
    })
}

/// Roles prefer an explicit source agent, then the system agent. As a last resort, they use the
/// only agent in the list if there's exactly one.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/agent-scope-config.ts#L214-L232>
pub(super) fn check(data: &Value, found: &mut Vec<Path>) {
    let defaults = &data["agents"]["defaults"];
    let global = Aliases::collect(defaults, &["agents", "defaults"], found);
    let mut agents = HashMap::new();
    global.validate(
        &global,
        &defaults["modelPolicy"]["allow"],
        &["agents", "defaults", "modelPolicy", "allow"],
        found,
    );
    for (id, agent) in members(data, "/agents/entries") {
        let local = Aliases::collect(agent, &["agents", "entries", id], found);
        global.validate(
            &local,
            &agent["modelPolicy"]["allow"],
            &["agents", "entries", id, "modelPolicy", "allow"],
            found,
        );
        // Roles look up the normalized ID in the original list. They can use the agent's aliases
        // only if the original key matches that ID.
        // <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/validation-core.ts#L348-L361>
        let normalized = id.to_lowercase();
        let role_aliases = if normalized == *id {
            local
        } else {
            Aliases::default()
        };
        agents.insert(normalized, role_aliases);
    }
    if agents.is_empty() {
        agents.insert(MAIN.to_owned(), Aliases::default());
    }
    for (role, definition) in members(data, "/gateway/roles/definitions") {
        let Some(policy) = definition.get("modelPolicy") else {
            continue;
        };
        let source = policy
            .get("sourceAgent")
            .and_then(Value::as_str)
            .map(str::trim);
        let requested = source.or_else(|| {
            defaults
                .pointer("/systemAgent/agentId")
                .and_then(Value::as_str)
                .map(str::trim)
        });
        let local = match requested {
            Some(id) if id.contains("${") => continue,
            Some(_) if source.is_some_and(|id| !is_agent_id(id) || id.starts_with('_')) => None,
            Some(id) => agents.get(&id.to_lowercase()),
            None if agents.len() == 1 => agents.values().next(),
            None => None,
        };
        let path = |key| ["gateway", "roles", "definitions", role, "modelPolicy", key];
        let Some(local) = local else {
            found.push(at(&path("sourceAgent")));
            continue;
        };
        for key in ["allow", "deny"] {
            global.validate(local, &policy[key], &path(key), found);
        }
    }
}
