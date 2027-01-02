//! Checks conditions the field table can't express, including relationships between fields, agent
//! IDs, address syntax and renamed legacy keys. Each check returns the error location as key names
//! from outermost to innermost.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.ts>
mod keys;
mod mcp;
mod models;
mod providers;
pub(super) mod sandbox;
mod senders;
mod values;
use serde_json::{Map, Value};
use std::collections::HashSet;

pub(super) const MAIN: &str = "main";

/// The location of an error.
type Path = Vec<String>;

/// Builds a location from nested key names.
fn at(keys: &[&str]) -> Path {
    keys.iter().map(|key| (*key).to_owned()).collect()
}

/// Members of an object. Other types have none.
fn members<'a>(data: &'a Value, pointer: &str) -> impl Iterator<Item = (&'a String, &'a Value)> {
    data.pointer(pointer)
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
}

/// Checks the entire merged configuration and returns every location that fails validation.
pub(super) fn conflicts(data: &Value) -> Vec<Path> {
    let mut found = Vec::new();
    agents(data, &mut found);
    senders::check(data, &mut found);
    keys::check(data, &mut found);
    persistent_hooks(data, &mut found);
    values::check(data, &mut found);
    // Only an agent's own execution policy can specify a machine allow list.
    // https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.agent-runtime.ts#L448
    if data.pointer("/tools/exec/allowMachines").is_some() {
        found.push(at(&["tools", "exec", "allowMachines"]));
    }
    references(data, &mut found);
    policy(data.get("tools"), &["tools"], &mut found);
    providers::check(data, &mut found);
    mcp::check(data, &mut found);
    found
}

/// Agent mappings that use persistent sessions must resolve to a session key. This check runs even
/// when webhooks are disabled.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L495-L516>
fn persistent_hooks(data: &Value, found: &mut Vec<Path>) {
    let Some(hooks) = data.get("hooks") else {
        return;
    };
    let present = |value: Option<&Value>| {
        value
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty())
    };
    if present(hooks.get("defaultSessionKey")) {
        return;
    }
    let Some(mappings) = hooks.get("mappings").and_then(Value::as_array) else {
        return;
    };
    if mappings.iter().any(|mapping| {
        mapping.get("sessionMode").and_then(Value::as_str) == Some("persistent")
            && matches!(
                mapping.get("action").and_then(Value::as_str),
                None | Some("agent")
            )
            && !present(mapping.get("sessionKey"))
            && mapping.get("transform").is_none()
    }) {
        found.push(at(&["hooks", "mappings"]));
    }
}

/// Agent IDs must be unique. Configurations with multiple agents must specify data ownership.
/// Without an explicit roster, OpenClaw supplies a `main` agent unless `ownership` is set. The old
/// `list` format is no longer valid.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.agents.ts>
fn agents(data: &Value, found: &mut Vec<Path>) {
    let Some(agents) = data.get("agents").and_then(Value::as_object) else {
        return;
    };
    // OpenClaw discards an empty `list` only when it uses the implicit agent roster.
    // https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/implicit-agent-roster.ts#L10
    if agents.get("list").is_some_and(|list| {
        list.as_array().is_none_or(|v| !v.is_empty())
            || agents.contains_key("ownership")
            || agents
                .get("entries")
                .is_some_and(|entries| entries.as_object().is_none_or(|v| !v.is_empty()))
    }) {
        found.push(at(&["agents", "list"]));
    }
    let explicit = agents.contains_key("ownership");
    let empty = Map::new();
    let entries = match agents.get("entries") {
        Some(Value::Object(entries)) => entries,
        Some(_) => return,
        None => &empty,
    };
    if entries.is_empty() && explicit {
        found.push(at(&["agents", "ownership"]));
    }
    let mut retired = false;
    let mut ids = HashSet::new();
    for (id, agent) in entries {
        if !is_agent_id(id) || !ids.insert(id.to_lowercase()) {
            found.push(at(&["agents", "entries", id]));
        }
        // The legacy flag is rejected before schema validation, even when its boolean value is
        // false.
        // <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/commands/doctor/shared/legacy-config-migrations.runtime.entries.ts>
        if agent.get("default").is_some_and(Value::is_boolean) {
            retired = true;
            found.push(at(&["agents", "entries", id, "default"]));
        }
        policy(
            agent.get("tools"),
            &["agents", "entries", id, "tools"],
            found,
        );
    }
    if !explicit && !retired && entries.len() > 1 {
        found.push(at(&["agents", "entries"]));
    }
}

/// Settings that reference agents must use IDs from the roster.
fn references(data: &Value, found: &mut Vec<Path>) {
    let ids: HashSet<String> = members(data, "/agents/entries")
        .map(|(id, _)| id.to_lowercase())
        .collect();
    let known = |id: &str| {
        if id.contains("${") {
            return true;
        }
        let id = id.trim().to_lowercase();
        ids.contains(&id) || ids.is_empty() && id == MAIN
    };
    for keys in [
        &["agents", "defaults", "systemAgent", "agentId"][..],
        &["talk", "agentId"],
    ] {
        let id = keys.iter().try_fold(data, |value, key| value.get(key));
        if id.and_then(Value::as_str).is_some_and(|id| !known(id)) {
            found.push(at(keys));
        }
    }
    let bindings = data.get("bindings").and_then(Value::as_array);
    for (n, binding) in bindings.into_iter().flatten().enumerate() {
        let id = binding.get("agentId").and_then(Value::as_str);
        if id.is_some_and(|id| id != MAIN && !known(id)) {
            found.push(at(&["bindings", &n.to_string(), "agentId"]));
        }
        // <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.agents.ts#L128-L152>
        if binding.get("type").and_then(Value::as_str) == Some("acp")
            && binding
                .pointer("/match/peer/id")
                .and_then(Value::as_str)
                .is_none_or(|id| id.trim().is_empty())
        {
            found.push(at(&["bindings", &n.to_string(), "match", "peer"]));
        }
    }
}

/// Checks the Gateway's listening scope, authentication and model lists after checking avatars and
/// duplicate directories.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/validation-core.ts#L269-L364>
pub(super) fn gateway_and_models(data: &Value, found: &mut Vec<Path>) {
    if matches!(
        data.pointer("/gateway/tailscale/mode")
            .and_then(Value::as_str),
        Some("serve" | "funnel")
    ) {
        let bind = data
            .pointer("/gateway/bind")
            .and_then(Value::as_str)
            .unwrap_or("loopback");
        let host = data
            .pointer("/gateway/customBindHost")
            .and_then(Value::as_str);
        if !bind.contains("${")
            && bind != "loopback"
            && !(bind == "custom" && host.is_some_and(loopback))
        {
            found.push(at(&["gateway", "bind"]));
        }
        if data.pointer("/gateway/auth/mode").and_then(Value::as_str) == Some("none") {
            found.push(at(&["gateway", "auth", "mode"]));
        }
    }
    models::check(data, found);
}

/// For Tailscale Serve or Funnel, a custom bind address must be an IPv4 loopback address in dotted
/// decimal notation. Defers checking unexpanded addresses until runtime.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/packages/net-policy/src/ip.ts#L131-L156>
fn loopback(host: &str) -> bool {
    let host = host.trim();
    let ip = host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(host);
    ip.contains("${")
        || ip
            .parse::<std::net::Ipv4Addr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// Agent IDs allow 1 to 64 ASCII letters, digits, underscores or hyphens, with no leading hyphen.
fn is_agent_id(id: &str) -> bool {
    const LENGTH: usize = 64;
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '_';
    id.len() <= LENGTH && id.starts_with(plain) && id.chars().all(|c| plain(c) || c == '-')
}

/// A single tool policy can't populate both `allow` and `alsoAllow`. The execution mode also can't
/// appear alongside either legacy field.
fn policy(tools: Option<&Value>, path: &[&str], found: &mut Vec<Path>) {
    let Some(tools) = tools else {
        return;
    };
    let filled = |value: &Value, key: &str| {
        value
            .get(key)
            .and_then(Value::as_array)
            .is_some_and(|list| !list.is_empty())
    };
    let clash = |value: &Value| filled(value, "allow") && filled(value, "alsoAllow");
    let mut report = |keys: &[&str]| found.push(at(path).into_iter().chain(at(keys)).collect());
    if clash(tools) {
        report(&["alsoAllow"]);
    }
    for group in ["byProvider", "toolsBySender"] {
        for (id, value) in members(tools, &format!("/{group}")) {
            if clash(value) {
                report(&[group, id]);
            }
        }
    }
    if let Some(exec) = tools.get("exec")
        && exec.get("mode").is_some()
        && (exec.get("security").is_some() || exec.get("ask").is_some())
    {
        report(&["exec", "mode"]);
    }
}
