//! Key-specific merge rules map legacy names to current ones, combine boolean and table forms of
//! feature switches into one table, and exclude keys a repository can't set. `value.rs` calls these
//! rules when merging two layers, and `mod.rs` calls them when reading a layer. `rows/source.rs`
//! uses the same table of legacy names to find the original text.
//!
//! Based on `key_aliases.rs`, `merge.rs`, and `loader/mod.rs` in Codex 0.180.0
//! (<https://github.com/openai/codex/tree/rust-v0.180.0/codex-rs/config/src>).

use super::{Broker, Value};
use crate::format::json::{Json, Node};

/// Each renamed key's containing table, old name, and new path relative to that table. If both
/// names appear in the same file, the old name has no effect.
pub(in crate::tools::codex::config) const RENAMED: [(&str, &str, &[&str]); 4] = [
    ("tui", "whimsy", &["effects", "starfield"]),
    ("features", "codex_hooks", &["hooks"]),
    (
        "memories",
        "no_memories_if_mcp_or_web_search",
        &["disable_on_external_context"],
    ),
    (
        "agents",
        "max_threads",
        &["max_concurrent_threads_per_session"],
    ),
];

/// Feature switches that accept either a boolean or a table.
const STRUCTURED_FEATURES: [&str; 8] = [
    "code_mode",
    "guardianv2",
    "guardianv3",
    "multi_agent_v2",
    "network_proxy",
    "send_message_to_user_async",
    "sleep_tool",
    "runtime_agent_instances",
];

/// Keys that repository configuration can't set. Listing a top-level table also excludes every key
/// beneath it. Providers, login, notifications, profiles, and telemetry are machine settings. The
/// remaining keys would let the repository relax restrictions on proxies, credentials, or
/// permissions.
const NOT_IN_A_PROJECT: [&[&str]; 27] = [
    &["openai_base_url"],
    &["chatgpt_base_url"],
    &["apps_mcp_product_sku"],
    &["responses_api_metadata"],
    &["model_provider"],
    &["model_providers"],
    &["notify"],
    &["profile"],
    &["profiles"],
    &["experimental_realtime_webrtc_call_base_url"],
    &["experimental_realtime_ws_base_url"],
    &["otel"],
    &["features", "respect_system_proxy"],
    &["features", "system_proxy_fallback"],
    &["features", "credential_masking"],
    &["features", "network_proxy", "credential_broker"],
    &["features", "network_proxy", "credentials"],
    &["features", "multi_agent_v2", "message_board_remote"],
    &["features", "guardianv3", "max_instruction_tokens"],
    &["features", "guardianv3", "shadow_board_limit_mib"],
    &["features", "guardianv3", "shadow_enabled"],
    &["features", "guardianv3", "shadow_variant_split"],
    // A quoted name containing a dot identifies a single feature outside the table above.
    &["features", "guardianv3.shadow_enabled"],
    &[
        "features",
        "guardianv3",
        "housekeeper",
        "routing_instructions",
    ],
    &[
        "features",
        "guardianv3",
        "reviewer",
        "retrieval_instructions",
    ],
    &["tui", "keymap", "chat", "previous_permission_mode"],
    &["tui", "keymap", "chat", "next_permission_mode"],
];

/// Checks whether the key at `names` has no effect in repository configuration. `names` lists the
/// path components from the top level down.
pub(in crate::tools::codex::config) fn ignored_in_project(
    names: &[&str],
    node: Option<&Node>,
    broker: &Broker,
) -> bool {
    NOT_IN_A_PROJECT
        .iter()
        .any(|ignored| names.starts_with(ignored))
        || matches!(
            names,
            ["features", "guardianv3"] | ["features", "guardianv3", "housekeeper" | "reviewer"]
        ) && node.is_some_and(|v| matches!(v.value, Json::Array(_)))
        || broker.excludes(names, node)
}

/// Removes ineffective keys from a repository layer. Removes tables emptied by this operation but
/// keeps tables that were already empty.
pub(super) fn drop_ignored<'a>(value: &mut Value<'a>, above: &mut Vec<&'a str>, broker: &Broker) {
    value.children.retain_mut(|child| {
        above.push(child.name());
        let inside = matches!(
            above.first(),
            Some(&"features" | &"shell_environment_policy" | &"tui")
        );
        let keep = if ignored_in_project(above, Some(child.node), broker) {
            false
        } else if inside && child.node.members().is_some() && !child.children.is_empty() {
            drop_ignored(child, above, broker);
            !child.children.is_empty()
        } else {
            true
        };
        above.pop();
        keep
    });
}

/// Replaces legacy key names in one layer with current names. Nodes still point to the original
/// text. In managed requirements, `feature_requirements` is the old name for `features`.
pub(super) fn rename(root: &mut Value, required: bool) {
    if required {
        rename_in(root, "feature_requirements", "features");
        network_requirement(root);
    }
    for (table, old, new) in RENAMED {
        if let Some(table) = root.get_mut(table) {
            match new {
                [name] => rename_in(table, old, name),
                [parent, name] => move_into(table, old, parent, name),
                _ => unreachable!("an alias must be in the original table or a direct child table"),
            }
        }
    }
}

/// Consolidates network settings into one table in each set of requirements before higher layers
/// override individual fields from lower layers. See
/// <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/requirements_layers/network.rs#L75-L100>.
fn network_requirement(root: &mut Value) {
    rename_in(root, "experimental_network", "network_proxy");
    let Some(permissions) = root.get_mut("permissions") else {
        return;
    };
    let Some(index) = permissions
        .children
        .iter()
        .position(|v| v.name() == "network")
    else {
        return;
    };
    let mut network = permissions.children.remove(index);
    if permissions.children.is_empty() {
        root.remove("permissions");
    }
    if root.get("network_proxy").is_none() {
        network.rename("network_proxy");
        root.set(network);
    }
}

/// Moves a legacy key into a subtable. If the new key already exists or a value of another type
/// occupies the subtable's location, just removes the legacy key.
fn move_into(table: &mut Value, old: &str, parent: &'static str, name: &'static str) {
    let Some(index) = table.children.iter().position(|v| v.name() == old) else {
        return;
    };
    let mut value = table.children.remove(index);
    value.rename(name);
    if let Some(destination) = table.get_mut(parent) {
        if destination.node.members().is_some() && destination.get(name).is_none() {
            destination.set(value);
        }
    } else {
        let mut destination =
            Value::read_keys(&table.original, table.node, table.source, |_| false);
        destination.rename(parent);
        destination.set(value);
        table.children.push(destination);
    }
}

/// Renames `old` to `new` in one table. Removes `old` if `new` already exists.
fn rename_in(table: &mut Value, old: &str, new: &'static str) {
    if table.get(new).is_some() {
        table.children.retain(|value| value.name() != old);
    } else if let Some(value) = table.get_mut(old) {
        value.rename(new);
    }
}

/// If `path` identifies a feature that accepts a boolean or a table, returns the table key that
/// corresponds to the boolean.
pub(in crate::tools::codex::config) fn toggle(path: &[&str]) -> Option<&'static str> {
    match path {
        ["features", "send_message_to_user_async"] => Some("root_agent"),
        ["features", feature] if STRUCTURED_FEATURES.contains(feature) => Some("enabled"),
        _ => None,
    }
}

/// The higher layer replaces this entire table. The status line's server and tool names form a pair
/// and must come from the same file.
pub(super) fn replaced_whole(path: &[&str]) -> bool {
    path == ["tui", "status_line_provider"]
}

/// Removes the lower layer's form when a higher layer uses a different one. Environment variable
/// selection can use either `filters` or the pair `exclude` and `include_only`.
pub(super) fn displace(lower: &mut Value, higher: &Value, path: &[&str]) {
    if let ["features", feature, "credentials"]
    | ["profiles", _, "features", feature, "credentials"] = path
        && STRUCTURED_FEATURES.contains(feature)
    {
        displace_providers(lower, higher);
        return;
    }
    if path != ["shell_environment_policy"] {
        return;
    }
    let displaced: &[&str] = if higher.get("filters").is_some() {
        &["exclude", "include_only"]
    } else if higher.get("exclude").is_some() || higher.get("include_only").is_some() {
        &["filters"]
    } else {
        return;
    };
    lower
        .children
        .retain(|value| !displaced.contains(&value.name()));
}

/// Removes the lower layer's provider when different providers use the same variable. If the higher
/// layer changes the variables of a provider with the same name, compares using the new values. See
/// <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/merge.rs#L128-L161>.
fn displace_providers(lower: &mut Value, higher: &Value) {
    for provider in &higher.children {
        let Some(env) = provider.get("env") else {
            continue;
        };
        if !matches!(env.node.value, Json::Array(_)) {
            continue;
        }
        lower.children.retain(|old| {
            let sources = higher
                .get(old.name())
                .and_then(|new| new.get("env"))
                .or_else(|| old.get("env"));
            old.name() == provider.name()
                || !sources.is_some_and(|sources| {
                    matches!(sources.node.value, Json::Array(_))
                        && sources
                            .children
                            .iter()
                            .filter_map(Value::as_str)
                            .any(|left| {
                                env.children.iter().filter_map(Value::as_str).any(|right| {
                                    left == right
                                        || cfg!(windows) && left.eq_ignore_ascii_case(right)
                                })
                            })
                })
        });
    }
}

/// Compares only hosts for network rules and preserves the winning key's original spelling for
/// display.
pub(super) fn same_name(path: &[&str], left: &str, right: &str) -> bool {
    left == right
        || match path {
            ["shell_environment_policy", "filters"] => left.to_lowercase() == right.to_lowercase(),
            ["permissions", _, "network", "domains"] | ["application", "network", "domains"] => {
                host(left) == host(right)
            }
            _ => false,
        }
}

/// Compares hosts the same way as the proxy. An IPv6 address without brackets can't be split at a
/// port separator. See
/// <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/network-proxy/src/domain_matcher.rs#L184-L231>.
fn host(name: &str) -> String {
    let name = name.trim();
    let host = if let Some((ip, _)) = name.strip_prefix('[').and_then(|s| s.split_once(']')) {
        ip
    } else if let Some((host, tail)) = name.split_once(':')
        && !tail.contains(':')
    {
        host
    } else {
        name
    };
    let lower = host.trim_end_matches('.').to_ascii_lowercase();
    if let Some((ip, scope)) = lower.split_once("%25")
        && ip.parse::<std::net::IpAddr>().is_ok()
    {
        return format!("{ip}%{scope}");
    }
    lower
}
