//! Checks container environment variables against the sandbox each agent uses. Reports errors in
//! the configuration that supplied the value.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/validation-core.ts#L366-L440>
use super::{Path, at, members};
use serde_json::Value;
use std::collections::HashSet;

/// Docker and Podman accept variables one line at a time. Names must work across platforms. Values
/// can't span lines or contain null characters.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/infra/container-env-file.ts#L3-L14>
fn invalid(name: &str, value: &Value) -> bool {
    !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        || value
            .as_str()
            .is_some_and(|s| !s.contains("${") && s.contains(['\r', '\n', '\0']))
}

/// Selects the backend from the agent settings, then the global settings, falling back to Docker.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/sandbox/config-contract.ts#L6-L17>
fn container(local: &Value, defaults: &Value) -> bool {
    let backend = [local, defaults]
        .into_iter()
        .filter_map(|sandbox| sandbox.get("backend")?.as_str().map(str::trim))
        .find(|s| !s.is_empty())
        .unwrap_or("docker");
    backend.eq_ignore_ascii_case("docker") || backend.eq_ignore_ascii_case("podman")
}

/// Shared sandboxes use only the defaults. Agents can override individual values in other
/// sandboxes. Checks each default used by at least one container.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/sandbox/config-contract.ts#L41-L54>
pub(in crate::tools::openclaw) fn check(data: &Value, found: &mut Vec<Path>) {
    let defaults = data
        .pointer("/agents/defaults/sandbox")
        .unwrap_or(&Value::Null);
    let invalid_defaults: Vec<_> = members(defaults, "/docker/env")
        .filter(|(name, value)| invalid(name, value))
        .map(|(key, _)| key)
        .collect();
    let mut overridden: Option<HashSet<&String>> = None;
    let mut agents = members(data, "/agents/entries").peekable();
    if agents.peek().is_none() && container(&Value::Null, defaults) {
        overridden = Some(HashSet::new());
    }
    for (id, agent) in agents {
        let local = agent.get("sandbox").unwrap_or(&Value::Null);
        if !container(local, defaults) {
            continue;
        }
        let scope = local
            .get("scope")
            .or_else(|| defaults.get("scope"))
            .and_then(Value::as_str);
        let mut own = HashSet::new();
        if scope != Some("shared") {
            for (key, value) in members(local, "/docker/env") {
                own.insert(key);
                if !scope.is_some_and(|s| s.contains("${")) && invalid(key, value) {
                    found.push(at(&[
                        "agents", "entries", id, "sandbox", "docker", "env", key,
                    ]));
                }
            }
        }
        match &mut overridden {
            Some(keys) => keys.retain(|k| own.contains(k)),
            None => overridden = Some(own),
        }
    }
    if let Some(keys) = overridden {
        for name in invalid_defaults {
            if !keys.contains(name) {
                found.push(at(&[
                    "agents", "defaults", "sandbox", "docker", "env", name,
                ]));
            }
        }
    }
}
