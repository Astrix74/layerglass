//! Checks fields that require a specific boolean value and the conditions for browsers, broadcasts,
//! and remote execution.
use super::{Path, at, members};
use serde_json::Value;

/// After merging, some fields accept only one boolean value, either off or on.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts>
pub(super) fn check(data: &Value, found: &mut Vec<Path>) {
    for (key, value) in members(data, "/meta/migrations") {
        if value.as_bool() == Some(false) {
            found.push(at(&["meta", "migrations", key]));
        }
    }
    for path in [
        "cron/sessionRetention",
        "gateway/http/securityHeaders/strictTransportSecurity",
        "session/maintenance/archiveDashboardAfter",
        "session/maintenance/preserveRecent",
        "session/maintenance/resetArchiveRetention",
        "session/maintenance/maxDiskBytes",
    ] {
        if data.pointer(&format!("/{path}")).and_then(Value::as_bool) == Some(true) {
            found.push(path.split('/').map(str::to_owned).collect());
        }
    }
    for (name, profile) in members(data, "/browser/profiles") {
        if !name.is_empty()
            && name
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        {
            if !profile.is_object()
                || profile
                    .as_object()
                    .is_some_and(|map| map.values().any(deferred))
            {
                continue;
            }
            if let Some(key) = browser_problem(profile) {
                let mut path = at(&["browser", "profiles", name]);
                if !key.is_empty() {
                    path.push(key.to_owned());
                }
                found.push(path);
            }
        } else {
            found.push(at(&["browser", "profiles", name]));
        }
    }
    for (name, _) in members(data, "/gateway/nodes/ssh") {
        if !machine(name) {
            found.push(at(&["gateway", "nodes", "ssh", name]));
        }
    }
    for (id, agent) in members(data, "/agents/entries") {
        if let Some(list) = agent
            .pointer("/tools/exec/allowMachines")
            .and_then(Value::as_array)
            && list
                .iter()
                .any(|v| !deferred(v) && v.as_str().is_some_and(|name| !machine(name)))
        {
            found.push(at(&[
                "agents",
                "entries",
                id,
                "tools",
                "exec",
                "allowMachines",
            ]));
        }
    }
    broadcast(data, found);
    if let Some(prefix) = data
        .pointer("/diagnostics/otel/metricNamePrefix")
        .and_then(Value::as_str)
        && !prefix.is_empty()
        && !prefix.contains("${")
        && (!prefix.starts_with(|c: char| c.is_ascii_alphabetic())
            || !prefix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_./-".contains(&b)))
    {
        // <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.logging.ts#L4-L7>
        found.push(at(&["diagnostics", "otel", "metricNamePrefix"]));
    }
    secret_env(data, found);
}

/// Environment variable names on a secret provider's allow list must start with a letter and
/// contain only uppercase letters, digits, and underscores.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.core.ts#L45-L84>
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/secrets/ref-contract.ts#L14>
fn secret_env(data: &Value, found: &mut Vec<Path>) {
    for (id, provider) in members(data, "/secrets/providers") {
        for key in ["allowlist", "passEnv"] {
            let Some(list) = provider.get(key).and_then(Value::as_array) else {
                continue;
            };
            for (index, value) in list.iter().enumerate() {
                if let Some(name) = value.as_str()
                    && !deferred(value)
                    && (name.len() > 128
                        || !name.starts_with(|c: char| c.is_ascii_uppercase())
                        || !name
                            .bytes()
                            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'))
                {
                    found.push(at(&["secrets", "providers", id, key, &index.to_string()]));
                }
            }
        }
    }
}

/// When a value references an environment variable, the file text alone can't establish whether
/// it's valid.
fn deferred(value: &Value) -> bool {
    value.as_str().is_some_and(|s| s.contains("${"))
}

/// Machine names start with a letter or digit. Length is measured in UTF-16 code units.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.node-host.ts#L6>
fn machine(name: &str) -> bool {
    name.encode_utf16().count() <= 48
        && name.chars().next().is_some_and(char::is_alphanumeric)
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-'))
        && name.trim_end() == name
        && !matches!(name, "prototype" | "constructor")
}

/// Returns the field that's incompatible with the driver or engine. Flags the entire profile if the
/// connection address is missing.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L50>
fn browser_problem(profile: &Value) -> Option<&'static str> {
    let driver = profile.get("driver").and_then(Value::as_str);
    let url = profile
        .get("cdpUrl")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if driver != Some("existing-session")
        && profile
            .get("userDataDir")
            .and_then(Value::as_str)
            .is_some_and(|dir| !dir.is_empty())
    {
        return Some("userDataDir");
    }
    if driver == Some("extension") && !url.is_empty() {
        return Some("cdpUrl");
    }
    if matches!(
        profile.get("engine").and_then(Value::as_str),
        Some("lightpanda" | "kitesurf")
    ) {
        if !url
            .split_once("://")
            .is_some_and(|(scheme, host)| matches!(scheme, "ws" | "wss") && !host.is_empty())
        {
            return Some("cdpUrl");
        }
        if profile.get("attachOnly").and_then(Value::as_bool) != Some(true) {
            return Some("attachOnly");
        }
        if driver.is_some_and(|d| d != "openclaw") {
            return Some("driver");
        }
        return [
            "cdpPort",
            "userDataDir",
            "mcpCommand",
            "mcpArgs",
            "headless",
            "executablePath",
        ]
        .into_iter()
        .find(|key| profile.get(*key).is_some());
    }
    (!matches!(driver, Some("existing-session" | "extension"))
        && profile.get("cdpPort").is_none()
        && url.is_empty())
    .then_some("")
}

/// Checks broadcast recipients against the original IDs. Uses `main` from the implicit list if no
/// agents are configured.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.ts#L51>
fn broadcast(data: &Value, found: &mut Vec<Path>) {
    let agents = data.pointer("/agents/entries").and_then(Value::as_object);
    for (peer, entry) in members(data, "/broadcast") {
        if peer == "strategy" {
            continue;
        }
        let ids = entry.get("agents").unwrap_or(entry);
        if ids.as_array().is_some_and(|ids| {
            ids.iter().any(|id| {
                !deferred(id)
                    && id.as_str().is_some_and(|id| {
                        agents
                            .filter(|a| !a.is_empty())
                            .map_or(id != super::MAIN, |a| !a.contains_key(id))
                    })
            })
        }) {
            let mut path = at(&["broadcast", peer]);
            if entry.is_object() {
                path.push("agents".into());
            }
            found.push(path);
        }
    }
}
