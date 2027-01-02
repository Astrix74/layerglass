//! Types the existing readers use in managed requirements. Original fields remain in the report. A
//! type error leaves the enabled state unknown. Fields follow the official
//! `ConfigRequirementsToml`, `FeatureRequirementsToml`, and `ModelProviderInfo` definitions.

use crate::format::json::{Json, Node};
use std::path::Path;

/// Validates the requirements that enforced configuration, hooks, and MCP actually use. Unknown
/// top-level keys still appear as written.
pub(super) fn valid(root: &Node) -> bool {
    root.members().is_some()
        && [
            "model_provider",
            "chatgpt_base_url",
            "cli_auth_credentials_store",
        ]
        .iter()
        .all(|name| optional(root, name, string))
        && ["sqlite_home", "log_dir", "model_catalog_json"]
            .iter()
            .all(|name| optional(root, name, absolute_path))
        && [
            "check_for_update_on_startup",
            "allow_login_shell",
            "allow_managed_hooks_only",
        ]
        .iter()
        .all(|name| optional(root, name, boolean))
        && ["allow_local", "allow_appshots", "allow_remote_control"]
            .iter()
            .all(|name| optional(root, name, boolean))
        && lists(root)
        && optional(root, "model_providers", |node| map(node, provider))
        && optional(root, "feedback", |node| {
            node.members().is_some() && optional(node, "enabled", boolean)
        })
        && optional(root, "features", features)
        && optional(root, "feature_requirements", features)
        && !(root.get("features").is_some() && root.get("feature_requirements").is_some())
        && optional(root, "otel", otel)
        && optional(root, "hooks", super::hooks::valid)
        && optional(root, "mcp_servers", super::mcp::servers)
        && optional(root, "plugins", |node| {
            map(node, |plugin| {
                plugin.members().is_some() && optional(plugin, "mcp_servers", super::mcp::servers)
            })
        })
}

/// Lists that restrict the available choices. The approval policy and reviewer lists must be
/// nonempty, and the sandbox list must include read-only mode. Otherwise, Codex rejects the entire
/// set of requirements (see `ConfigRequirements::try_from` in `config_requirements.rs`).
fn lists(root: &Node) -> bool {
    let words = |allowed: &'static [&'static str]| {
        move |node: &Node| node.as_str().is_some_and(|word| allowed.contains(&word))
    };
    let filled = |node: &Node| matches!(&node.value, Json::Array(items) if !items.is_empty());
    let policy = words(&["untrusted", "on-request", "on-failure", "never"]);
    let sandbox = words(&[
        "read-only",
        "workspace-write",
        "danger-full-access",
        "external-sandbox",
    ]);
    optional(root, "allowed_approval_policies", |node| {
        filled(node) && array(node, |item| policy(item) || item.get("granular").is_some())
    }) && optional(root, "allowed_approvals_reviewers", |node| {
        filled(node) && array(node, words(&["user", "auto_review", "guardian_subagent"]))
    }) && optional(root, "allowed_sandbox_modes", |node| {
        array(node, sandbox)
            && matches!(&node.value, Json::Array(items)
                if items.iter().any(|item| item.as_str() == Some("read-only")))
    }) && optional(root, "allowed_web_search_modes", |node| {
        array(node, words(&["disabled", "cached", "indexed", "live"]))
    }) && optional(root, "allowed_model_providers", |node| array(node, string))
        && optional(root, "allowed_permission_profiles", |node| {
            map(node, boolean)
        })
        && optional(root, "default_permissions", string)
        && optional(root, "gateway", |node| {
            node.get("base_url").is_some_and(string)
        })
}

/// The field is optional but must have the expected type if present.
pub(super) fn optional(node: &Node, key: &str, valid: impl FnOnce(&Node) -> bool) -> bool {
    node.get(key).is_none_or(valid)
}

/// Checks that every value in a table of named entries has the same required structure.
pub(super) fn map(node: &Node, valid: impl Fn(&Node) -> bool) -> bool {
    node.members()
        .is_some_and(|members| members.iter().all(|member| valid(&member.value)))
}

/// Checks that every list entry has the specified structure. An empty list is valid.
pub(super) fn array(node: &Node, valid: impl Fn(&Node) -> bool) -> bool {
    matches!(&node.value, Json::Array(items) if items.iter().all(valid))
}

/// Checks for a boolean field.
pub(super) fn boolean(node: &Node) -> bool {
    matches!(node.value, Json::Bool(_))
}

/// Checks for a string field. Comparisons and path resolution use the original unmasked text.
pub(super) fn string(node: &Node) -> bool {
    node.as_str().is_some()
}

/// Checks for an absolute local file path. These managed fields use the official `AbsolutePathBuf`
/// type.
fn absolute_path(node: &Node) -> bool {
    node.as_str()
        .is_some_and(|path| Path::new(path).is_absolute())
}

/// Checks for an unsigned integer field. Relies on the TOML parser for valid forms such as
/// separators, a leading plus sign, and hexadecimal notation.
pub(super) fn unsigned(node: &Node) -> bool {
    match &node.value {
        Json::Number(value) => value
            .parse::<toml_edit::Value>()
            .ok()
            .and_then(|value| value.as_integer())
            .is_some_and(|value| value >= 0),
        _ => false,
    }
}

/// Runtime switches use booleans. `runtime_agent_instances` also accepts the documented structured
/// settings.
fn features(node: &Node) -> bool {
    node.members().is_some_and(|members| {
        members.iter().all(|member| {
            if member.name == "runtime_agent_instances" && member.value.members().is_some() {
                optional(&member.value, "enabled", boolean)
                    && optional(&member.value, "mode", string)
            } else {
                boolean(&member.value)
            }
        })
    })
}

/// Reads each provider as a complete table. Checks the fields currently used for display and
/// selection along with common connection fields.
fn provider(node: &Node) -> bool {
    node.members().is_some()
        && [
            "name",
            "base_url",
            "model_catalog_url",
            "env_key",
            "env_key_instructions",
            "experimental_bearer_token",
            "project_id",
            "location",
            "credential_file",
            "wire_api",
        ]
        .iter()
        .all(|name| optional(node, name, string))
        && [
            "requires_openai_auth",
            "supports_websockets",
            "supports_standalone_web_search",
        ]
        .iter()
        .all(|name| optional(node, name, boolean))
        && [
            "request_max_retries",
            "stream_max_retries",
            "stream_idle_timeout_ms",
            "websocket_connect_timeout_ms",
        ]
        .iter()
        .all(|name| optional(node, name, unsigned))
        && ["query_params", "http_headers", "env_http_headers"]
            .iter()
            .all(|name| optional(node, name, |node| map(node, string)))
        && ["auth", "gateway_oauth", "aws", "capabilities"]
            .iter()
            .all(|name| optional(node, name, |node| node.members().is_some()))
}

/// Known managed OTEL fields. Preserves the complete exporter transport table for display in the
/// shared value tree.
fn otel(node: &Node) -> bool {
    node.members().is_some_and(|members| {
        members.iter().all(|member| {
            let value = &member.value;
            match member.name.as_str() {
                "environment" | "headers_helper" => string(value),
                "headers_helper_refresh_interval_ms" => unsigned(value),
                "log_sse_deltas"
                | "log_user_prompt"
                | "log_agent_responses"
                | "log_guardian_assessments" => boolean(value),
                "exporter" | "trace_exporter" | "metrics_exporter" => {
                    string(value) || value.members().is_some()
                }
                "tool_result" => {
                    value.members().is_some() && optional(value, "max_bytes", unsigned)
                }
                "span_attributes" | "resource_attributes" => map(value, string),
                "tracestate" => map(value, |value| map(value, string)),
                _ => false,
            }
        })
    })
}
