//! OpenCode accepts both formats in one `mcp` object. It processes the legacy format first
//! regardless of JSON key order. See <https://opencode.ai/docs/migrate-v1/> and
//! <https://opencode.ai/docs/mcp-servers/>. Field checks follow
//! <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/normalize.ts>.
use super::values::{PAIRS, STRINGS, is_false, object};
use crate::format::shape::{
    Shape::{self, *},
    field, fits,
};
use crate::model::declaration::{Category, Reason};
use crate::sources::{
    Discovery, Fact,
    declarations::State::*,
    json::Document,
    mcp::{Decision, Servers},
};
use serde_json::Value;

/// Legacy servers sit alongside `servers` and `timeout`. Those keys also count as servers if they
/// specify a connection type. `legacy` indicates a 1.x installation.
pub(super) fn apply(
    servers: &mut Servers,
    scan: &mut Discovery<'_>,
    file: usize,
    doc: &Document,
    legacy: bool,
) {
    let direct = |node: &Value| {
        matches!(
            node.get("type").and_then(Value::as_str),
            Some("local" | "remote")
        )
    };
    let container = !doc.data.pointer("/mcp/servers").is_some_and(|node| {
        direct(node)
            || node.get("type").is_none() && node.get("enabled").is_some_and(Value::is_boolean)
    });
    servers.group(
        scan,
        file,
        doc,
        "/mcp",
        container.then_some("servers"),
        |_, scan, entry| {
            let typed = entry.node.get("type").is_some();
            if entry.name == "timeout" && !direct(entry.node) {
                return None;
            }
            if !legacy && !typed && entry.node.get("enabled").is_some_and(Value::is_boolean) {
                // Version 2.x ignores entries containing only a switch. They no longer modify
                // servers from lower layers.
                let fact = Fact::new(
                    Category::Mcp,
                    entry.name,
                    Disabled,
                    Reason::NotRead,
                    entry.at.clone(),
                );
                scan.record(entry.file, fact);
                return None;
            }
            Some(connection(
                entry.node,
                "enabled",
                legacy && entry.has_previous,
            ))
        },
    );
    if !container {
        return;
    }
    servers.group(scan, file, doc, "/mcp/servers", None, |_, _, entry| {
        Some(connection(entry.node, "disabled", false))
    });
}

/// Statically validates a local command array or remote URL. `switch` names this format's switch
/// field. The other format's switch and extra fields are ignored. `inherits` means 1.x may supply
/// missing connection details from a lower layer, so confirmation requires the actual entry point.
fn connection(node: &Value, switch: &str, inherits: bool) -> Decision {
    let value = node.get(switch);
    let enabled = value
        .and_then(Value::as_bool)
        .is_none_or(|on| on == (switch == "enabled"));
    let mut valid = node.is_object() && value.is_none_or(Value::is_boolean);
    let mut state = Selected;
    let mut reason = Reason::DeclaredHere;
    let mut uncertain = false;
    let complete = match node.get("type").and_then(Value::as_str) {
        Some("local") => node
            .get("command")
            .is_some_and(|value| fits(value, &STRINGS, &mut Vec::new())),
        Some("remote") => node.get("url").is_some_and(Value::is_string),
        _ => false,
    };
    if !complete && inherits {
        state = Unconfirmed;
        reason = Reason::EntryPointRequired;
        uncertain = true;
    } else if !complete {
        valid = false;
        reason = Reason::MissingConnection;
    } else {
        valid &= options(node, switch == "enabled");
    }

    Decision {
        state,
        reason,
        valid,
        enabled,
        inherited: false,
        uncertain,
    }
}

/// Checks only fields used by the given format and connection type. The new format also accepts
/// numeric timeouts.
/// <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/schema/src/mcp.ts#L7-L78>
/// <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/v1/config/mcp.ts>
fn options(node: &Value, old: bool) -> bool {
    const TIMEOUT: Shape = object(&[
        field("startup", PositiveWhole),
        field("catalog", PositiveWhole),
        field("execution", PositiveWhole),
    ]);
    let accepts = |key: &str, shape: Shape| {
        node.get(key)
            .is_none_or(|v| fits(v, &shape, &mut Vec::new()))
    };
    accepts("codemode", Switch)
        && (accepts("timeout", PositiveWhole) || !old && accepts("timeout", TIMEOUT))
        && (old
            || accepts("pool", Switch)
                && accepts("protocol", Word(&["legacy", "auto", "2026-07-28"])))
        && if node["type"] == "local" {
            accepts("cwd", Text) && accepts("environment", PAIRS)
        } else {
            accepts("headers", PAIRS)
                && (old || accepts("identity", Text))
                && node.get("oauth").is_none_or(|value| oauth(value, old))
        }
}

/// Legacy authorization settings also accept snake_case. If both spellings are present, camelCase
/// wins.
/// <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/normalize.ts#L331-L352>
fn oauth(value: &Value, old: bool) -> bool {
    if is_false(value) {
        return true;
    }
    let field = |key: &str, camel: &str| {
        value.get(if old && value.get(camel).is_some() {
            camel
        } else {
            key
        })
    };
    value.is_object()
        && value.get("scope").is_none_or(Value::is_string)
        && (old
            || value
                .get("auth_server_metadata_url")
                .is_none_or(Value::is_string))
        && field("client_id", "clientId").is_none_or(Value::is_string)
        && field("client_secret", "clientSecret").is_none_or(Value::is_string)
        && field("redirect_uri", "redirectUri").is_none_or(Value::is_string)
        && field("callback_port", "callbackPort")
            .is_none_or(|v| fits(v, &Whole(1, 65535), &mut Vec::new()))
}
