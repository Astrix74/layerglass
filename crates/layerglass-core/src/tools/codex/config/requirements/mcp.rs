//! Checks types and regular expressions in managed MCP allow lists. Distinguishes malformed rules
//! from valid rules that don't match. Fields follow the official `codex_protocol::mcp_policy`
//! definitions. Matching follows the same documentation as the MCP reader.

use super::schema::{array, map, string};
use crate::format::json::Node;
use regex::Regex;

/// Maps names to server constraints. Each entry must have a parseable `identity`.
pub(super) fn servers(node: &Node) -> bool {
    map(node, |server| server.get("identity").is_some_and(identity))
}

/// Legacy identities use a string in `command` or `url`. Structured identities require a single
/// complete command or URL matcher.
fn identity(node: &Node) -> bool {
    if node.get("command").is_some_and(string) || node.get("url").is_some_and(string) {
        return true;
    }
    let Some(members) = node.members().filter(|members| members.len() == 1) else {
        return false;
    };
    match members[0].name.as_str() {
        "command" => command(&members[0].value),
        "url" => matcher(&members[0].value),
        _ => false,
    }
}

/// A command matcher requires a complete `executable` and ordered `args`. Field names must match
/// the official structure.
fn command(node: &Node) -> bool {
    node.members().is_some_and(|members| {
        members
            .iter()
            .all(|member| matches!(member.name.as_str(), "executable" | "args"))
    }) && node.get("executable").is_some_and(string)
        && node.get("args").is_some_and(|node| array(node, matcher))
}

/// Checks a matcher for a single argument or URL. Regular expressions use the same anchors as
/// actual matching to cover the entire value.
fn matcher(node: &Node) -> bool {
    let Some(mode) = node.get("match").and_then(Node::as_str) else {
        return false;
    };
    let field = match mode {
        "exact" | "prefix" => "value",
        "regex" => "expression",
        _ => return false,
    };
    let Some(value) = node.get(field).and_then(Node::as_str) else {
        return false;
    };
    node.members().is_some_and(|members| {
        members
            .iter()
            .all(|member| member.name == "match" || member.name == field)
    }) && (mode != "regex" || Regex::new(&format!("^(?:{value})$")).is_ok())
}
