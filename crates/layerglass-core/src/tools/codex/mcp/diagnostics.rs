//! Diagnostics for Codex MCP transport fields, based on merged configuration values that retain
//! each node's source.

use crate::model::{DefinitionDiagnostic, DiagnosticReason, Written};
use crate::tools::codex::config::merge::Value;

/// Returns the node's own location, which can differ from the location of the merged server table.
pub(super) fn written(value: &Value) -> Written {
    value.original.written(value.node)
}

/// The two transports are mutually exclusive under the Codex transport deserialization rules in
/// config/src/mcp_types.rs.
pub(super) fn transport(key: String, server: &Value) -> Option<DefinitionDiagnostic> {
    let command = server.get("command");
    let url = server.get("url");
    let invalid: Vec<_> = [("command", command), ("url", url)]
        .into_iter()
        .filter(|(_, value)| {
            value.is_some_and(|node| node.as_str().is_none_or(|s| s.trim().is_empty()))
        })
        .collect();
    if !invalid.is_empty() {
        let at = invalid[0].1.map(written);
        return DefinitionDiagnostic::required(
            key,
            invalid
                .into_iter()
                .map(|(name, _)| name.to_owned())
                .collect(),
            at,
        );
    }
    match (command, url) {
        (Some(command), Some(url)) => Some(DefinitionDiagnostic {
            related: vec![written(command)],
            ..DefinitionDiagnostic::new(
                key,
                DiagnosticReason::TransportConflict,
                Some(written(url)),
            )
        }),
        (None, None) => DefinitionDiagnostic::required(key, vec!["command / url".to_owned()], None),
        (Some(command), None) => incompatible(
            key,
            server,
            command,
            &[
                "http_headers",
                "env_http_headers",
                "bearer_token_env_var",
                "bearer_token",
                "http_headers_helper",
                "oauth",
                "oauth_resource",
                "auth",
            ],
        ),
        (None, Some(url)) => {
            if let Some(helper) = server.get("http_headers_helper")
                && helper.as_str().is_some_and(|s| s.trim().is_empty())
            {
                return DefinitionDiagnostic::required(
                    key,
                    vec!["http_headers_helper".into()],
                    Some(written(helper)),
                );
            }
            incompatible(
                key,
                server,
                url,
                &["args", "env", "env_vars", "cwd", "bearer_token"],
            )
        }
    }
}

/// Codex 0.177.3 checks the two transports separately in config/src/mcp_types.rs. Old fields left
/// in place by a higher layer after merging still count.
fn incompatible(
    key: String,
    server: &Value,
    transport: &Value,
    fields: &[&str],
) -> Option<DefinitionDiagnostic> {
    let mut conflicts = fields.iter().filter_map(|field| server.get(field));
    let first = conflicts.next()?;
    Some(DefinitionDiagnostic {
        related: std::iter::once(transport)
            .chain(conflicts)
            .map(written)
            .collect(),
        ..DefinitionDiagnostic::new(
            key,
            DiagnosticReason::TransportConflict,
            Some(written(first)),
        )
    })
}

/// Checks whether a server issue prevents Codex from reading the entire configuration. An empty
/// command or address only prevents a connection. Codex rejects the other invalid forms.
pub(super) fn blocks_configuration(server: &Value) -> bool {
    let blank = |value: &Value| value.as_str().is_some_and(|text| text.trim().is_empty());
    match (server.get("command"), server.get("url")) {
        (Some(only), None) | (None, Some(only)) => !blank(only),
        _ => true,
    }
}
