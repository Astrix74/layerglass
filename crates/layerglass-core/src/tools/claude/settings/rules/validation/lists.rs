//! Repairs type errors in managed lists. An empty allow list still imposes a restriction. An
//! invalid value for an entire deny list is removed. See
//! <https://code.claude.com/docs/en/managed-settings#keys-that-fail-closed> and settings-reference.

use super::{Normalized, Value, entries};
use crate::model::Shape;

/// Checks whether one list entry meets the structural requirements of the current setting.
type Validator = fn(&Value<'_>) -> bool;

/// How to handle an invalid value for an entire list.
#[derive(Clone, Copy)]
enum InvalidList {
    /// Keeps an empty list so the restriction stays in effect.
    Empty,
    /// Removes the key without adding any restrictions or grants.
    Remove,
}

/// For a known list path, returns whether to keep the list. For other paths, returns `None` so
/// normal object handling applies.
pub(super) fn repair(value: &mut Value<'_>, path: &[&str]) -> Option<bool> {
    let (valid, invalid): (Validator, InvalidList) = match path {
        ["allowedMcpServers"] => (entries::mcp_allow, InvalidList::Empty),
        ["deniedMcpServers"] => (entries::mcp_deny, InvalidList::Remove),
        ["allowedProviders"] => (entries::provider, InvalidList::Empty),
        ["allowedHttpHookUrls"] => (entries::text, InvalidList::Empty),
        ["httpHookAllowedEnvVars"] => (entries::text, InvalidList::Empty),
        ["allowedChannelPlugins"] => (entries::channel_plugin, InvalidList::Empty),
        ["strictKnownMarketplaces"] => (entries::marketplace_allow, InvalidList::Empty),
        ["blockedMarketplaces"] => (entries::marketplace_deny, InvalidList::Remove),
        ["availableModels"] => (entries::text, InvalidList::Empty),
        ["deniedModels"] => (entries::text, InvalidList::Remove),
        ["permissions", "allow" | "deny" | "ask"] => (entries::text, InvalidList::Remove),
        ["permissions", "additionalDirectories"]
        | [
            "autoMode",
            "allow" | "soft_deny" | "hard_deny" | "environment",
        ] => (entries::text, InvalidList::Remove),
        ["sandbox", "excludedCommands"]
        | [
            "sandbox",
            "network",
            "allowedDomains" | "deniedDomains" | "allowUnixSockets",
        ]
        | [
            "sandbox",
            "filesystem",
            "allowRead" | "allowWrite" | "denyRead" | "denyWrite",
        ]
        | ["sandbox", "ignoreViolations", _] => (entries::text, InvalidList::Remove),
        _ => return None,
    };
    let keep = filter(value, valid, invalid);
    // Sandbox lists with no valid entries have no effect. An empty ordinary allow list still
    // matters.
    Some(keep && !(path.first() == Some(&"sandbox") && value.items.is_empty()))
}

/// Removes invalid entries individually and records structural changes. An allow list of the wrong
/// type becomes empty. A deny list of the wrong type is discarded entirely.
fn filter(value: &mut Value<'_>, valid: Validator, invalid: InvalidList) -> bool {
    if value.shape() != Shape::List {
        return match invalid {
            InvalidList::Empty => {
                value.normalize(Normalized::List);
                true
            }
            InvalidList::Remove => false,
        };
    }
    let before = value.items.len();
    value.items.retain(valid);
    value.original &= before == value.items.len();
    true
}
