//! Structural requirements for entries in managed lists. Checks only documented field types. The
//! corresponding readers handle URL matching and policy enforcement. See allowedMcpServers,
//! allowedProviders, allowedChannelPlugins, strictKnownMarketplaces, and permissions in
//! <https://code.claude.com/docs/en/settings-reference>.

use super::Value;
use crate::format::json::{Json, Node};
use crate::model::Shape;

/// Ordinary string lists accept any string, preserving content wherever the documentation imposes
/// no further restrictions.
pub(super) fn text(value: &Value<'_>) -> bool {
    value.text().is_some()
}

/// Checks whether the original node is a string to determine whether a malformed restriction also
/// revokes a grant.
pub(super) fn plain_text(node: &Node) -> bool {
    node.as_str().is_some()
}

/// Known API provider names. New names need to be added as the official list changes. Unknown names
/// are removed under the documented rules.
pub(super) fn provider(value: &Value<'_>) -> bool {
    matches!(
        value.text(),
        Some(
            "anthropic"
                | "bedrock"
                | "vertex"
                | "foundry"
                | "anthropicAws"
                | "anthropicGoogleCloud"
                | "mantle"
                | "customEndpoint"
                | "gateway"
        )
    )
}

/// A plugin ID consists of a plugin name and a marketplace name separated by a single @.
pub(super) fn plugin_id(name: &str) -> bool {
    name.split_once('@').is_some_and(|(plugin, marketplace)| {
        !plugin.is_empty()
            && !marketplace.is_empty()
            && !marketplace.contains('@')
            && !name.chars().any(char::is_whitespace)
            && !name.chars().any(char::is_control)
    })
}

/// A channel accepts a full plugin ID or an object that explicitly names the plugin and
/// marketplace.
pub(super) fn channel_plugin(value: &Value<'_>) -> bool {
    if let Some(name) = value.text() {
        return plugin_id(name);
    }
    value.shape() == Shape::Map
        && ["plugin", "marketplace"].iter().all(|key| {
            value
                .get(key)
                .and_then(Value::text)
                .is_some_and(|name| !name.is_empty())
        })
}

/// The MCP allow list requires names in the documented ASCII format.
pub(super) fn mcp_allow(value: &Value<'_>) -> bool {
    mcp(value, false)
}

/// The MCP deny list also accepts connector display names containing spaces. Leading or trailing
/// whitespace makes the name invalid.
pub(super) fn mcp_deny(value: &Value<'_>) -> bool {
    mcp(value, true)
}

/// An MCP entry specifies a name, a complete command array, or a URL pattern. Other fields remain
/// available for display in the original entry. The Claude Code 2.1.323 schema strips unknown keys
/// first, then checks that exactly one of these three known fields is present.
fn mcp(value: &Value<'_>, denied: bool) -> bool {
    if value.shape() != Shape::Map {
        return false;
    }
    let mut identifiers = value.members.iter().filter(|member| {
        matches!(
            member.written.name.as_str(),
            "serverName" | "serverCommand" | "serverUrl"
        )
    });
    let Some(member) = identifiers.next() else {
        return false;
    };
    if identifiers.next().is_some() {
        return false;
    }
    match member.written.name.as_str() {
        "serverName" => member.value.text().is_some_and(|name| {
            !name.is_empty()
                && if denied {
                    name.trim() == name
                } else {
                    name.bytes().all(|letter| {
                        letter.is_ascii_alphanumeric() || matches!(letter, b'-' | b'_')
                    })
                }
        }),
        "serverCommand" => {
            member.value.shape() == Shape::List
                && !member.value.items.is_empty()
                && member.value.items.iter().all(text)
        }
        "serverUrl" => member.value.text().is_some(),
        _ => false,
    }
}

/// Checks the structure of a marketplace allow list entry. Preserves JavaScript regular expressions
/// as written. The core can't use another regular expression syntax to tell whether they compile in
/// JavaScript.
pub(super) fn marketplace_allow(value: &Value<'_>) -> bool {
    marketplace(value)
}

/// The marketplace deny list uses the same field structure. Expressions that can't match are
/// retained under the documented rules.
pub(super) fn marketplace_deny(value: &Value<'_>) -> bool {
    marketplace(value)
}

/// Required fields for each marketplace source type and the types of optional refs, paths, and
/// request headers.
fn marketplace(value: &Value<'_>) -> bool {
    let Some(source) = value.get("source").and_then(Value::text) else {
        return false;
    };
    let required = match source {
        "github" => "repo",
        "git" | "url" => "url",
        "file" | "directory" => "path",
        "hostPattern" => "hostPattern",
        "pathPattern" => "pathPattern",
        "skills-dir" => return true,
        _ => return false,
    };
    value.get(required).is_some_and(text)
        && ["ref", "path"]
            .iter()
            .all(|key| value.get(key).is_none_or(text))
        && value.get("headers").is_none_or(|headers| {
            matches!(headers.node.value, Json::Object(_))
                && headers.members.iter().all(|header| text(&header.value))
        })
}
