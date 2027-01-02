//! MCP entries can launch a local server, connect to a server by URL or adjust an existing
//! connection.
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/mcpCore/config-schema.ts>
use super::super::schema::TIMEOUT;
use crate::format::shape::{Field, Others, Shape, field, fits, required};
use serde_json::Value;

/// Fields allowed for every connection type.
const COMMON: [Field; 6] = [
    field("enabled", Shape::Switch),
    field("deferred", Shape::Switch),
    field("startupTimeoutMs", TIMEOUT),
    field("toolTimeoutMs", TIMEOUT),
    field("enabledTools", NAMES),
    field("disabledTools", NAMES),
];
const NAMES: Shape = Shape::List(&Shape::Text, 0);
const PAIRS: Shape = Shape::Map(&Shape::Text);

const LOCAL: Shape = Shape::Object(
    &[
        required("command", Shape::Filled),
        field("args", NAMES),
        field("env", PAIRS),
        field("cwd", Shape::Text),
        field("executor", Shape::Word(&["local", "kaos"])),
        field("environment_id", Shape::Filled),
        COMMON[0],
        COMMON[1],
        COMMON[2],
        COMMON[3],
        COMMON[4],
        COMMON[5],
    ],
    Others::Ignored,
);

const REMOTE: Shape = Shape::Object(
    &[
        required("url", Shape::Address),
        field("headers", PAIRS),
        field("auth", Shape::Word(&["oauth"])),
        field("bearerTokenEnvVar", Shape::Filled),
        COMMON[0],
        COMMON[1],
        COMMON[2],
        COMMON[3],
        COMMON[4],
        COMMON[5],
    ],
    Others::Ignored,
);

/// An entry that only adjusts an existing connection. Any other field disqualifies it as an
/// adjustment.
/// <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/mcpCore/config-override.ts>
const ADJUSTMENT: Shape = Shape::Object(
    &[COMMON[0], COMMON[1], COMMON[4], COMMON[5]],
    Others::Refused,
);

/// Whether the entry only adjusts an existing connection.
pub(super) fn adjusts(node: &Value) -> bool {
    fits(node, &ADJUSTMENT, &mut Vec::new())
}

/// Whether the server starts locally. Without `transport`, a `command` indicates a local launch and
/// a `url` indicates a connection by address. Returns no result if the transport is unclear.
/// <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/mcpCore/config-schema.ts>
pub(in super::super) fn is_local(node: &Value) -> Option<bool> {
    let text = |key: &str| node.get(key).is_some_and(Value::is_string);
    match node.get("transport") {
        Some(kind) => match kind.as_str() {
            Some("stdio") => Some(true),
            Some("http" | "sse") => Some(false),
            _ => None,
        },
        None if text("command") => Some(true),
        None if text("url") => Some(false),
        None => None,
    }
}

/// Whether the entry defines a complete connection.
pub(in super::super) fn connects(node: &Value) -> bool {
    let Some(local) = is_local(node) else {
        return false;
    };
    let shape = if local { &LOCAL } else { &REMOTE };
    fits(node, shape, &mut Vec::new())
}
