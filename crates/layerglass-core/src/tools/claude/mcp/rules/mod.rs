//! Claude MCP loading rules. The reader supplies the original server definitions and combined
//! effective settings. Comparisons use the original values, and the reader masks the report. For
//! list matching order and managed server requirements, see
//! <https://code.claude.com/docs/en/managed-mcp>.

/// Wildcard rules for hosts, ports, and paths in URL lists.
mod url;

use crate::format::json::{Json, Node};
use crate::model::{McpOff, Source};
use crate::tools::claude::settings::rules::{Effective, Value};

/// The result of applying the lists to one server. `None` means the available files allow loading.
/// The result stays unknown when environment variables affect matching. The `source` parameter
/// identifies where the definition comes from. The `provided` flag indicates `managedMcpServers`,
/// and `skills_directory` indicates a plugin in the skills directory.
pub(crate) fn off(
    effective: &Effective<'_>,
    name: &str,
    server: &Node,
    source: Source,
    provided: bool,
    skills_directory: bool,
) -> Option<McpOff> {
    let transport = server.get("type").and_then(Node::as_str).unwrap_or("stdio");
    if provided && !valid_provided(name, server) {
        return Some(McpOff::InvalidManaged);
    }
    if crate::tools::claude::settings::rules::customization::blocked(
        effective,
        source,
        crate::model::KindId::Mcp,
        skills_directory,
    ) {
        return Some(McpOff::PluginOnly);
    }
    if transport == "sdk" {
        return None;
    }
    let denied = effective.get(&["deniedMcpServers"]);
    let deny = matches(denied, name, server, false);
    if deny == Some(true) {
        return Some(McpOff::Denied);
    }
    let skip_allow = source == Source::Managed && (provided || !variables_outside_env(server));
    let allowed = effective.get(&["allowedMcpServers"]);
    let allow = if skip_allow || allowed.is_none() {
        Some(true)
    } else {
        matches(allowed, name, server, true)
    };
    // A definite failure to match the allow list rules out loading even if an unresolved deny rule
    // might also match.
    if allow == Some(false) {
        Some(McpOff::NotAllowed)
    } else if deny.is_none() || allow.is_none() {
        Some(McpOff::UnknownPolicy)
    } else {
        None
    }
}

/// Checks entries by name if given, otherwise by URL or command. If any allow entry specifies the
/// relevant URL or command field for this transport, names alone can't grant access. A matching
/// name can still deny access.
fn matches(list: Option<&Value<'_>>, name: &str, server: &Node, allow: bool) -> Option<bool> {
    let Some(list) = list else {
        return Some(false);
    };
    let remote = matches!(
        server.get("type").and_then(Node::as_str),
        Some("http" | "sse" | "streamable-http")
    );
    let identity = if remote { "serverUrl" } else { "serverCommand" };
    let require_identity = allow && list.items.iter().any(|entry| entry.get(identity).is_some());
    let mut unknown = false;
    for entry in &list.items {
        let matched = if let Some(expected) = entry.get("serverName").and_then(Value::text) {
            Some(!require_identity && expected == name)
        } else if remote {
            entry
                .get("serverUrl")
                .and_then(Value::text)
                .map_or(Some(false), |pattern| {
                    let Some(actual) = server.get("url").and_then(Node::as_str) else {
                        return Some(false);
                    };
                    if pattern.contains("${") || actual.contains("${") {
                        None
                    } else {
                        url::matches(pattern, actual)
                    }
                })
        } else {
            entry
                .get("serverCommand")
                .map_or(Some(false), |command| command_matches(command, server))
        };
        match matched {
            Some(true) => return Some(true),
            None => unknown = true,
            Some(false) => {}
        }
    }
    (!unknown).then_some(false)
}

/// Compares the command and each argument exactly. If any part depends on the launch environment,
/// only a live session can establish the full identity.
fn command_matches(expected: &Value<'_>, server: &Node) -> Option<bool> {
    let Some(program) = server.get("command").and_then(Node::as_str) else {
        return Some(false);
    };
    let arguments = match server.get("args").map(|node| &node.value) {
        Some(Json::Array(items)) => items.iter().filter_map(Node::as_str).collect(),
        _ => Vec::new(),
    };
    let actual: Vec<_> = std::iter::once(program).chain(arguments).collect();
    let expected: Vec<_> = expected.items.iter().filter_map(Value::text).collect();
    if actual.len() != expected.len() {
        return Some(false);
    }
    let mut unknown = false;
    for (actual, expected) in actual.into_iter().zip(expected) {
        if actual.contains("${") || expected.contains("${") {
            unknown = true;
        } else if actual != expected {
            return Some(false);
        }
    }
    (!unknown).then_some(true)
}

/// Checks whether managed-mcp.json uses variables outside env, which determines whether the allow
/// list applies.
fn variables_outside_env(server: &Node) -> bool {
    server.members().is_some_and(|members| {
        members
            .iter()
            .any(|member| member.name != "env" && contains_variable(&member.value))
    })
}

/// Whether any part of the value tree references a runtime variable.
fn contains_variable(node: &Node) -> bool {
    match &node.value {
        Json::String(text) => text.contains("${"),
        Json::Array(items) => items.iter().any(contains_variable),
        Json::Object(members) => members
            .iter()
            .any(|member| contains_variable(&member.value)),
        _ => false,
    }
}

/// Servers supplied through managed settings require a fixed remote HTTPS connection. Malformed
/// entries stay visible but are marked as unable to load.
fn valid_provided(name: &str, server: &Node) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
        && matches!(
            server.get("type").and_then(Node::as_str),
            Some("http" | "sse" | "streamable-http")
        )
        && server
            .get("url")
            .and_then(Node::as_str)
            .is_some_and(url::is_https)
        && ["command", "args", "env", "headersHelper"]
            .iter()
            .all(|key| server.get(key).is_none())
        && !contains_variable(server)
        && !has_control(server)
}

/// Control characters and invisible formatting characters invalidate the entire connection entry
/// supplied by the administrator.
fn has_control(node: &Node) -> bool {
    let hidden = |text: &str| {
        text.chars().any(|ch| {
        ch.is_control() || matches!(ch, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    })
    };
    match &node.value {
        Json::String(text) => hidden(text),
        Json::Array(items) => items.iter().any(has_control),
        Json::Object(members) => members
            .iter()
            .any(|member| hidden(&member.name) || has_control(&member.value)),
        _ => false,
    }
}
