//! Validates one MCP server declaration. Sessions normalize older syntax first, then check each
//! field by connection type. Extra fields also count as errors.
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/config/schema.ts>
//! and
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/shared/src/mcp.ts>
use crate::format::shape::{Field, Others, Shape, field, fits, required};
use crate::sources::mcp::address;
use serde_json::{Map, Value};

/// The validation result and enabled state of one server declaration.
pub(super) struct Check {
    pub valid: bool,
    /// Whether the server is enabled. Either the old or the new switch can disable it.
    pub enabled: bool,
}

/// Combines fields common to all connection types with fields specific to each type.
macro_rules! server {
    ($($own:expr),* $(,)?) => {
        Shape::Object(
            &[
                field("alwaysLoad", Shape::Switch),
                field("isolation", Shape::Word(&["session", "workspace"])),
                field("protocolVersion", Shape::Word(&["auto", "legacy", "2026-07-28"])),
                field("enabled", Shape::Switch),
                field("timeoutMs", Shape::Positive),
                $($own),*
            ],
            Others::Refused,
        )
    };
}

/// An object with string values for environment variables and request headers.
const TEXT_MAP: Shape = Shape::Map(&Shape::Text);

/// Authorization settings. The `type` field determines which fields are required.
const OAUTH: Field = field(
    "oauth",
    Shape::Tagged(
        "type",
        &[
            (
                "client_credentials",
                Shape::Object(
                    &[
                        required("clientId", Shape::Filled),
                        required("clientSecret", Shape::Filled),
                        field("clientName", Shape::Filled),
                        field("scope", Shape::Text),
                    ],
                    Others::Refused,
                ),
            ),
            (
                "authorization_code",
                Shape::Object(
                    &[
                        field("clientId", Shape::Filled),
                        field("clientSecret", Shape::Filled),
                        field("clientName", Shape::Filled),
                        field("redirectPath", Shape::Filled),
                        field("scope", Shape::Text),
                    ],
                    Others::Refused,
                ),
            ),
        ],
    ),
);

const REMOTE: Shape = server![
    required("url", Shape::Filled),
    field("headers", TEXT_MAP),
    OAUTH,
];

/// The three connection types the command-line client accepts.
const SERVER: Shape = Shape::Tagged(
    "type",
    &[
        (
            "stdio",
            server![
                required("command", Shape::Filled),
                field("args", Shape::List(&Shape::Text, 0)),
                field("cwd", Shape::Filled),
                field("env", TEXT_MAP),
            ],
        ),
        ("http", REMOTE),
        ("sse", REMOTE),
    ],
);

/// Checks each field against the session schema.
pub(super) fn check(node: &Value) -> Check {
    let Some(server) = node.as_object() else {
        return Check {
            valid: false,
            enabled: true,
        };
    };
    let off = |key| server.get(key) == Some(&Value::Bool(false));
    Check {
        valid: fits(
            &Value::Object(normalized(server, node)),
            &SERVER,
            &mut Vec::new(),
        ),
        enabled: !off("enable") && !off("enabled"),
    }
}

/// Normalizes legacy syntax before session validation.
fn normalized(server: &Map<String, Value>, node: &Value) -> Map<String, Value> {
    let mut result = server.clone();
    if let Some(environment) = result.remove("environment")
        && !result.contains_key("env")
    {
        result.insert("env".to_owned(), environment);
    }
    if let Some(Value::Bool(on)) = result.remove("enable") {
        // Either switch can disable the server. A legacy `enable: false` overwrites `enabled`
        // before validation, even if its type was wrong.
        if !on {
            result.insert("enabled".to_owned(), Value::Bool(false));
        }
    }
    // Discard both timeout fields imported from other tools.
    result.remove("timeout");
    result.remove("startup_timeout_sec");
    let kind = match result.get("type").and_then(Value::as_str) {
        Some("remote") => Some("http"),
        Some(_) => None,
        None if address(node, "command") => Some("stdio"),
        None if address(node, "url") => Some("http"),
        None => None,
    };
    if let Some(kind) = kind {
        result.insert("type".to_owned(), Value::String(kind.to_owned()));
    }
    let remote = matches!(
        result.get("type").and_then(Value::as_str),
        Some("http" | "sse")
    );
    if let Some(headers) = result.remove("http_headers")
        && remote
        && !result.contains_key("headers")
    {
        result.insert("headers".to_owned(), headers);
    }
    result
}

/// Sessions remove the legacy computer use service after merging the lists. The plugin host
/// overrides any plugin ID the user supplies.
/// <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/bootstrap/src/mcp-config.ts#L169-L194>
pub(super) fn retired(name: &str, node: &Value, official: Option<bool>) -> bool {
    let Some(command) = node.get("command").and_then(Value::as_str) else {
        return false;
    };
    if name == "node_repl"
        || node
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(|kind| kind != "stdio")
    {
        return false;
    }
    name == "computer-use"
        || official.unwrap_or_else(|| {
            node.get("env")
                .or_else(|| node.get("environment"))
                .and_then(|env| env.get("ZCODE_PLUGIN_ID"))
                .and_then(Value::as_str)
                .is_some_and(|id| {
                    id.trim()
                        .eq_ignore_ascii_case("computer-use@zcode-plugins-official")
                })
        })
        || cua_package(command)
        || node
            .get("args")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .any(cua_package)
}

/// Checks both the package specifier and the last path component. Accepts versions, extras, and
/// Python submodules.
/// <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/shared/src/mcp.ts#L238-L279>
fn cua_package(value: &str) -> bool {
    let matches = |text: &str| {
        text.replace('_', "-")
            .strip_prefix("zcode-cua")
            .is_some_and(|tail| {
                tail.is_empty() || tail.starts_with(['[', '@', '.']) || tail.starts_with("==")
            })
    };
    matches(value)
        || value
            .trim_end_matches(['/', '\\'])
            .rsplit(['/', '\\'])
            .next()
            .is_some_and(matches)
}
