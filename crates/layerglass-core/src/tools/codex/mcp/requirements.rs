//! Managed restrictions on Codex MCP servers. Both the server name and connection identity must
//! match the requirements. Comparisons use the original values and follow the `requirements.toml`
//! entry in the official config reference. Executables must match exactly. Individual arguments and
//! URLs support exact matches, prefixes, and regular expressions that match the entire value.

use crate::format::json::Json;
use crate::tools::codex::config::{Effective, Value};
use regex::Regex;

/// With a managed `plugins` table, a plugin server must be listed under that plugin's `mcp_servers`
/// and match its identity rule. Other servers use the top-level `mcp_servers` table. If the
/// relevant top-level table is absent, this check allows the server.
pub(super) fn allows(effective: &Effective, plugin: Option<&str>, server: &Value) -> bool {
    let Some(root) = effective.required() else {
        return true;
    };
    let table = if let Some(plugin) = plugin {
        let Some(plugins) = root.get("plugins") else {
            return true;
        };
        let Some(table) = plugins
            .get(plugin)
            .and_then(|value| value.get("mcp_servers"))
        else {
            return false;
        };
        table
    } else {
        let Some(table) = root.get("mcp_servers") else {
            return true;
        };
        table
    };
    let Some(identity) = table
        .get(server.name())
        .and_then(|value| value.get("identity"))
    else {
        return false;
    };
    // For the official legacy identity format, try a string `command` first, then a string `url`.
    // Other fields with those names may be ignored as extra fields.
    if let Some(command) = identity
        .get("command")
        .filter(|value| value.as_str().is_some())
    {
        return command_matches(command, server);
    }
    if let Some(url) = identity.get("url").filter(|value| value.as_str().is_some()) {
        return matcher(url, server.get("url").and_then(Value::as_str));
    }
    if let Some(command) = identity.get("command") {
        return command_matches(command, server);
    }
    identity
        .get("url")
        .is_some_and(|rule| matcher(rule, server.get("url").and_then(Value::as_str)))
}

/// A string command rule compares only the executable. A table also requires the same number of
/// arguments, each matching in order.
fn command_matches(rule: &Value, server: &Value) -> bool {
    let executable = server.get("command").and_then(Value::as_str);
    if let Some(expected) = rule.as_str() {
        return executable == Some(expected);
    }
    let Some(expected) = rule.get("executable").and_then(Value::as_str) else {
        return false;
    };
    if executable != Some(expected) {
        return false;
    }
    let Some(args) = rule
        .get("args")
        .filter(|value| matches!(value.node.value, Json::Array(_)))
    else {
        return false;
    };
    let actual = server
        .get("args")
        .filter(|value| matches!(value.node.value, Json::Array(_)));
    let actual = actual.map_or(&[][..], |value| value.children.as_slice());
    args.children.len() == actual.len()
        && args
            .children
            .iter()
            .zip(actual)
            .all(|(rule, actual)| matcher(rule, actual.as_str()))
}

/// Compares a single string. A regular expression must match the entire value. Rejects invalid
/// patterns and unknown matching methods.
fn matcher(rule: &Value, actual: Option<&str>) -> bool {
    let Some(actual) = actual else {
        return false;
    };
    if let Some(expected) = rule.as_str() {
        return actual == expected;
    }
    match rule.get("match").and_then(Value::as_str) {
        Some("exact") => rule.get("value").and_then(Value::as_str) == Some(actual),
        Some("prefix") => rule
            .get("value")
            .and_then(Value::as_str)
            .is_some_and(|prefix| actual.starts_with(prefix)),
        Some("regex") => rule
            .get("expression")
            .and_then(Value::as_str)
            .and_then(|pattern| Regex::new(&format!("^(?:{pattern})$")).ok())
            .is_some_and(|regex| regex.is_match(actual)),
        _ => false,
    }
}
