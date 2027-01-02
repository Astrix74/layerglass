//! Keys whose possible values the administrator restricts. When a file specifies a value outside
//! the list, Codex warns at startup and uses the fallback from the requirements. These rules
//! reproduce that behavior and leave allowed values unchanged. Missing permission selections can
//! also trigger a fallback. `requirements.rs` applies these rules after enforcing required values.
//!
//! Based on `config_requirements.rs` (how lists become restrictions) and on
//! `apply_requirement_constrained_value` and `resolve_default_permissions` in
//! `core/src/config/mod.rs` in Codex 0.180.0
//! (<https://github.com/openai/codex/tree/rust-v0.180.0/codex-rs>).

use super::Value;
use crate::format::json::Json;

/// Fallback order for web search. The first entry here that appears in the allow list wins.
const WEB_SEARCH: [&str; 3] = ["cached", "indexed", "live"];
/// If the list allows both built-in permission profiles and specifies no default, the first one is
/// the default.
const BUILT_IN_PERMISSIONS: [&str; 2] = [":workspace", ":read-only"];
/// A retired approval policy that causes Codex to reject the entire configuration.
pub(in crate::tools::codex::config) const RETIRED_APPROVAL: &str = "untrusted";
pub(in crate::tools::codex::config) const PERMISSIONS: &str = "allowed_permission_profiles";

/// Checks effective configuration values against their respective allow lists.
pub(super) fn apply<'a>(config: &mut Value<'a>, required: &Value<'a>) {
    // The approval policy and reviewer each fall back to the first entry in their list.
    for (key, list) in [
        ("approval_policy", "allowed_approval_policies"),
        ("approvals_reviewer", "allowed_approvals_reviewers"),
    ] {
        // The retired value invalidates the entire configuration before fallback can apply.
        // `startup.rs` reports it.
        let retired = config.get(key).and_then(Value::as_str) == Some(RETIRED_APPROVAL);
        if !retired
            && let Some(allowed) = refused(config, required, key, list)
            && let Some(first) = allowed.children.first()
        {
            config.set(first.decides(key, list, None));
        }
    }
    // The sandbox falls back to read-only, which every valid list includes. `remote_sandbox_config`
    // changes the list by hostname. Keep the original value because we don't check the hostname
    // here.
    let sandboxes = "allowed_sandbox_modes";
    if required.get("remote_sandbox_config").is_none()
        && let Some(allowed) = refused(config, required, "sandbox_mode", sandboxes)
    {
        config.set(allowed.decides("sandbox_mode", sandboxes, Some("read-only")));
    }
    // Disabling web search is always allowed. Disable it if the list offers no other choice.
    let searches = "allowed_web_search_modes";
    if let Some(allowed) = refused(config, required, "web_search", searches)
        && config.get("web_search").and_then(Value::as_str) != Some("disabled")
    {
        let mode = WEB_SEARCH
            .into_iter()
            .find(|mode| listed(allowed, mode))
            .unwrap_or("disabled");
        config.set(allowed.decides("web_search", searches, Some(mode)));
    }
    permissions(config, required);
}

/// When an allow list restricts permission profiles, use the managed default for a missing or
/// disallowed selection. If no default is set, select `:workspace` if the list allows both
/// `:workspace` and `:read-only`.
fn permissions<'a>(config: &mut Value<'a>, required: &Value<'a>) {
    let Some(allowed) = required.get(PERMISSIONS) else {
        return;
    };
    let allows = |name: &str| allowed.get(name).and_then(Value::boolean) == Some(true);
    let selected = config.get("default_permissions").and_then(Value::as_str);
    if selected.is_some_and(allows) {
        return;
    }
    if let Some(default) = required.get("default_permissions") {
        config.set(default.decides("default_permissions", "default_permissions", None));
    } else if BUILT_IN_PERMISSIONS.into_iter().all(allows) {
        config.set(allowed.decides(
            "default_permissions",
            PERMISSIONS,
            Some(BUILT_IN_PERMISSIONS[0]),
        ));
    }
}

/// Returns the allow list named by `list` if `key` is set to a value outside that list.
fn refused<'r, 'a>(
    config: &Value<'a>,
    required: &'r Value<'a>,
    key: &str,
    list: &str,
) -> Option<&'r Value<'a>> {
    let allowed = required.get(list)?;
    let written = config.get(key)?;
    let found = allowed
        .children
        .iter()
        .any(|choice| same(Some(choice), Some(written)));
    (!found).then_some(allowed)
}

/// Checks whether the list includes `mode`.
fn listed(allowed: &Value, mode: &str) -> bool {
    allowed
        .children
        .iter()
        .any(|choice| choice.as_str() == Some(mode))
}

/// Checks whether two values specify the same choice. Treats legacy names as their current
/// equivalents. Compares tables entry by entry, treating missing switches as off, as with the
/// fields of `granular`.
fn same(left: Option<&Value>, right: Option<&Value>) -> bool {
    let table = |value: Option<&Value>| value.is_some_and(|value| value.node.members().is_some());
    if table(left) || table(right) {
        let names = |value: Option<&Value>| -> Vec<String> {
            value.map_or_else(Vec::new, |value| {
                value
                    .children
                    .iter()
                    .map(|child| child.name().to_owned())
                    .collect()
            })
        };
        return names(left).iter().chain(&names(right)).all(|name| {
            same(
                left.and_then(|value| value.get(name)),
                right.and_then(|value| value.get(name)),
            )
        });
    }
    let word = |value: Option<&Value>| {
        value.and_then(Value::as_str).map(|word| match word {
            "on-failure" => "on-request".to_owned(),
            "guardian_subagent" => "auto_review".to_owned(),
            _ => word.to_owned(),
        })
    };
    let on = |value: Option<&Value>| {
        value.is_some_and(|value| matches!(value.node.value, Json::Bool(true)))
    };
    word(left) == word(right) && on(left) == on(right)
}
