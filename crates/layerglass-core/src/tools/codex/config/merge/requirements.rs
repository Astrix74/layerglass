//! How managed requirements affect the effective Codex configuration. Merges sources into
//! requirements first, then applies enforced values to ordinary configuration. The rules follow the
//! official config-reference entry for requirements.toml and
//! `ConfigRequirementsToml::apply_exact_to_config` and `requirements_layers` in codex/config.

use super::{Value, limits, providers};

/// Configuration fields that managed requirements replace directly by name, following the official
/// `apply_exact_to_config` implementation.
const EXACT: [&str; 8] = [
    "cli_auth_credentials_store",
    "chatgpt_base_url",
    "sqlite_home",
    "log_dir",
    "model_catalog_json",
    "model_provider",
    "check_for_update_on_startup",
    "allow_login_shell",
];

/// OTEL values replaced in full. The `span_attributes`, `resource_attributes`, and `tracestate`
/// tables still merge by member.
const ATOMIC_OTEL: [&str; 11] = [
    "headers_helper",
    "headers_helper_refresh_interval_ms",
    "tool_result",
    "log_sse_deltas",
    "log_user_prompt",
    "log_agent_responses",
    "log_guardian_assessments",
    "environment",
    "exporter",
    "trace_exporter",
    "metrics_exporter",
];

/// Enforced fields that appear on the ordinary configuration page. Allow lists, hook definitions,
/// and defaults conditional on the session have their own consumers.
pub(crate) fn projects(key: &str) -> bool {
    EXACT.contains(&key) || matches!(key, "model_providers" | "features" | "feedback" | "otel")
}

/// Merges managed requirements. Replaces individual atomic OTEL values in full and fills in other
/// tables key by key in order of precedence.
pub(super) fn merge<'a>(lower: &mut Value<'a>, higher: Value<'a>) {
    remove_replaced(lower, &higher, "otel", &ATOMIC_OTEL);
    lower.merge(higher);
}

/// Applies validated requirements over ordinary configuration, then replaces values outside the
/// allow lists. Replaces entire providers by ID to avoid retaining user addresses or credential
/// fields.
pub(crate) fn apply<'a>(
    config: Option<Value<'a>>,
    mut required: Value<'a>,
    readable: impl FnOnce(&Value) -> bool,
) -> Option<Value<'a>> {
    providers::expand(&mut required);
    let mut forced = required.clone();
    forced.children.retain(|value| projects(value.name()));
    if let Some(feedback) = forced.get_mut("feedback") {
        feedback.children.retain(|value| value.name() == "enabled");
    }
    forced
        .children
        .retain(|value| value.node.members().is_none() || !value.children.is_empty());
    let configured = config.is_some();
    // Start with an empty table if there's no ordinary configuration so the administrator's
    // defaults still apply.
    let mut config = config.unwrap_or_else(|| {
        let mut empty = required.clone();
        empty.children.clear();
        empty
    });
    if !forced.children.is_empty() {
        if let Some(providers) = forced.get("model_providers") {
            let names: Vec<_> = providers.children.iter().map(Value::name).collect();
            remove_replaced(&mut config, &forced, "model_providers", &names);
        }
        merge(&mut config, forced);
    }
    // Apply enforced values first. Only configuration that parses as `ConfigToml` can fall back to
    // allowed values. See
    // <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core/src/config/mod.rs#L1770>.
    if required
        .children
        .iter()
        .any(|v| v.name().starts_with("allowed_") || v.name() == "gateway")
        && readable(&config)
    {
        providers::choose(&mut config, &required);
        limits::apply(&mut config, &required);
    }
    (configured || !config.children.is_empty()).then_some(config)
}

/// Removes old members that require complete replacement before merging recursively. Each field of
/// the new value retains its own managed source.
fn remove_replaced(lower: &mut Value, higher: &Value, table: &str, names: &[&str]) {
    let Some(old) = lower.get_mut(table) else {
        return;
    };
    let Some(new) = higher.get(table) else {
        return;
    };
    old.children
        .retain(|value| !names.contains(&value.name()) || new.get(value.name()).is_none());
}
