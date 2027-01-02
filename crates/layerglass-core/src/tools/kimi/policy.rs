//! Administrator restrictions in `policy.toml` specify the allowed models, permission modes, hooks,
//! MCP servers and plugins. In a list, `*` matches any string.
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/app/managedPolicy/managedPolicy.ts>
use super::schema::{EVENTS, FILLED_TEXTS, object};
use crate::format::shape::{Shape, field, fits};
use serde_json::Value;

/// The administrator's `policy.toml`.
/// <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/app/managedPolicy/policySchema.ts>
pub(super) const POLICY: Shape = object(&[
    field(
        "models",
        object(&[
            field("allowed_providers", FILLED_TEXTS),
            field("allowed_models", FILLED_TEXTS),
            field("denied_models", FILLED_TEXTS),
        ]),
    ),
    field(
        "permission",
        object(&[
            field(
                "allowed_modes",
                Shape::List(&Shape::Word(&["manual", "auto", "yolo"]), 1),
            ),
            field("allow_managed_rules_only", Shape::Switch),
        ]),
    ),
    field(
        "hooks",
        object(&[
            field("allow_managed_only", Shape::Switch),
            field("disabled", Shape::List(&Shape::Word(EVENTS), 0)),
        ]),
    ),
    field("tools", object(&[field("disabled", FILLED_TEXTS)])),
    field(
        "mcp",
        object(&[
            field("allow_managed_only", Shape::Switch),
            field("allowed_servers", FILLED_TEXTS),
            field("denied_servers", FILLED_TEXTS),
        ]),
    ),
    field(
        "plugins",
        object(&[
            field("allow_managed_only", Shape::Switch),
            field("allowed_plugins", FILLED_TEXTS),
            field("denied_plugins", FILLED_TEXTS),
        ]),
    ),
]);

/// A valid policy. Without a policy file, no restrictions apply.
#[derive(Default)]
pub(super) struct Policy {
    file: Option<usize>,
    data: Value,
}

impl Policy {
    /// Applies a policy file that has already been read.
    pub(super) fn new(file: usize, data: Value) -> Self {
        Self {
            file: Some(file),
            data,
        }
    }

    /// The policy file ID recorded on restricted items.
    pub(super) fn file(&self) -> Option<usize> {
        self.file
    }

    /// Whether a model is allowed. `names` contains aliases and the actual model name. `providers`
    /// contains provider IDs and types.
    pub(super) fn model(&self, names: &[&str], providers: &[&str]) -> bool {
        self.within("/models/allowed_providers", providers)
            && !self.listed("/models/denied_models", names)
            && self.within("/models/allowed_models", names)
    }

    /// Whether a permission mode is allowed.
    pub(super) fn permission_mode(&self, mode: &str) -> bool {
        self.within("/permission/allowed_modes", &[mode])
    }

    /// Whether only administrator rules can approve tool calls.
    pub(super) fn managed_rules_only(&self) -> bool {
        self.on("/permission/allow_managed_rules_only")
    }

    /// Whether a hook can run for an event. `managed` indicates that the administrator supplied it.
    pub(super) fn hook(&self, event: &str, managed: bool) -> bool {
        (managed || !self.on("/hooks/allow_managed_only"))
            && !self.listed("/hooks/disabled", &[event])
    }

    /// Whether a connection to this MCP server is allowed.
    pub(super) fn server(&self, name: &str, managed: bool) -> bool {
        (managed || !self.on("/mcp/allow_managed_only"))
            && !self.listed("/mcp/denied_servers", &[name])
            && self.within("/mcp/allowed_servers", &[name])
    }

    /// Whether the plugin can be enabled. `managed` indicates that the administrator supplied it.
    pub(super) fn plugin(&self, id: &str, managed: bool) -> bool {
        (managed || !self.on("/plugins/allow_managed_only"))
            && !self.listed("/plugins/denied_plugins", &[id])
            && self.within("/plugins/allowed_plugins", &[id])
    }

    /// Whether a switch is on.
    fn on(&self, pointer: &str) -> bool {
        self.data.pointer(pointer) == Some(&Value::Bool(true))
    }

    /// Whether the list exists and matches at least one of the names.
    fn listed(&self, pointer: &str, names: &[&str]) -> bool {
        let list = self.data.pointer(pointer).and_then(Value::as_array);
        list.into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .any(|pattern| names.iter().any(|name| matches(name, pattern)))
    }

    /// Whether there's no allow list or the item is on it.
    fn within(&self, pointer: &str, names: &[&str]) -> bool {
        self.data.pointer(pointer).is_none() || self.listed(pointer, names)
    }
}

/// Whether a name matches a list entry. The wildcard `*` stands for text of any length.
fn matches(name: &str, pattern: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = name.strip_prefix(first) else {
        return false;
    };
    let mut parts: Vec<&str> = parts.collect();
    // Without `*`, require an exact match. Otherwise the last segment must match the end of the
    // name.
    let Some(last) = parts.pop() else {
        return rest.is_empty();
    };
    for part in parts {
        let Some(at) = rest.find(part) else {
            return false;
        };
        rest = &rest[at + part.len()..];
    }
    rest.ends_with(last)
}

/// The location of an error in the policy file. Returns no result if the format is valid.
pub(super) fn mismatch(value: &Value) -> Option<Vec<String>> {
    let mut path = Vec::new();
    (!fits(value, &POLICY, &mut path)).then_some(path)
}
