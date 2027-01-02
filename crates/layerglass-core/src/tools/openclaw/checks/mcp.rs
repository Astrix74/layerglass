//! Checks MCP server names and connection methods for the Gateway and nodes.
use super::{Path, at, is_agent_id, members};
use serde_json::{Map, Value};

/// Renamed legacy MCP keys. Any occurrence is an error.
const RETIRED_SERVER_KEYS: [&str; 9] = [
    "client_cert",
    "client_key",
    "connectTimeout",
    "connect_timeout",
    "disabled",
    "ssl_verify",
    "supports_parallel_tool_calls",
    "timeout",
    "workingDirectory",
];

/// Both locations share the same server field table. Nodes also require nonempty names without
/// leading or trailing whitespace.
pub(super) fn check(data: &Value, found: &mut Vec<Path>) {
    for (pointer, prefix) in [
        ("/mcp/servers", &["mcp", "servers"][..]),
        ("/nodeHost/mcp/servers", &["nodeHost", "mcp", "servers"][..]),
    ] {
        for (name, server) in members(data, pointer) {
            let mut path = at(prefix);
            path.push(name.clone());
            if prefix[0] == "nodeHost" && (name.trim() != name || name.is_empty()) {
                found.push(path);
            } else if let Some(server) = server.as_object()
                && let Some(key) = server_problem(name, server)
            {
                path.extend(key);
                found.push(path);
            }
        }
    }
}

/// The invalid key for one MCP server. Returns an empty path if the name itself is invalid.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.mcp-server.ts>
fn server_problem(name: &str, server: &Map<String, Value>) -> Option<Path> {
    if name == "__proto__" {
        return Some(Vec::new());
    }
    if let Some(key) = RETIRED_SERVER_KEYS
        .iter()
        .find(|key| server.contains_key(**key))
    {
        return Some(at(&[key]));
    }
    if let Some(codex) = server.get("codex") {
        if codex.get("default_tools_approval_mode").is_some() {
            return Some(at(&["codex", "default_tools_approval_mode"]));
        }
        if let Some(names) = codex.get("agents").and_then(Value::as_array)
            && names
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .any(|name| !name.contains("${") && (!is_agent_id(name) || name.starts_with('_')))
        {
            return Some(at(&["codex", "agents"]));
        }
    }
    let text = |key: &str| server.get(key).and_then(Value::as_str);
    let command = text("command").is_some_and(|command| !command.trim().is_empty());
    if text("url").is_some_and(|url| !is_web_address(url)) {
        return Some(at(&["url"]));
    }
    if text("transport") == Some("stdio") && !command {
        return Some(at(&["transport"]));
    }
    let oauth = server.get("oauth")?;
    if oauth
        .get("redirectUrl")
        .and_then(Value::as_str)
        .is_some_and(|url| !is_web_address(url))
    {
        return Some(at(&["oauth", "redirectUrl"]));
    }
    if let Some(url) = oauth.get("clientMetadataUrl").and_then(Value::as_str)
        && !url.contains("${")
        && (!is_web_address(url)
            || !url.trim().to_ascii_lowercase().starts_with("https://")
            || url
                .trim()
                .split_once("://")
                .and_then(|(_, rest)| rest.split(['?', '#']).next()?.split_once('/'))
                .is_none_or(|(_, path)| path.is_empty()))
    {
        return Some(at(&["oauth", "clientMetadataUrl"]));
    }
    let separate = oauth.get("identity").and_then(Value::as_str) == Some("per-requester");
    let fits = text("auth").is_some_and(|s| s == "oauth" || s.contains("${"))
        && oauth.get("authProfileId").is_none()
        && text("url").is_some()
        && !server.contains_key("command")
        && text("transport") != Some("stdio");
    (separate && !fits).then(|| at(&["oauth", "identity"]))
}

/// Whether a URL uses `http` or `https`. URLs containing environment variables can be resolved only
/// at runtime, so they don't count as invalid.
fn is_web_address(url: &str) -> bool {
    let lower = url.trim().to_lowercase();
    url.contains("${")
        || ["http://", "https://"].iter().any(|scheme| {
            lower.strip_prefix(scheme).is_some_and(|rest| {
                !rest.is_empty() && !rest.starts_with(['/', '?', '#']) && !rest.contains(' ')
            })
        })
}
