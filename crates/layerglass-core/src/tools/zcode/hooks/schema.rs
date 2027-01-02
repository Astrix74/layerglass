//! Validates hooks separately for runtime configuration and plugins. Plugin hooks require whole
//! numbers of milliseconds, allow empty status text, and accept extra fields in groups.
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/contracts/src/hooks/index.ts#L393-L423>
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/config/schema.ts#L239-L295>
use super::super::schema::TEXTS;
use crate::format::shape::{Field, Others, Shape, field, fits, required};
use serde_json::Value;

const ON_ERROR: Shape = Shape::Word(&["allow", "deny"]);

/// A hook action. Its `type` determines which fields are allowed.
macro_rules! action {
    ($timeout:expr, $status:expr) => {
        Shape::Tagged(
            "type",
            &[
                (
                    "process",
                    Shape::Object(
                        &[
                            required("command", Shape::Filled),
                            field("enabled", Shape::Switch),
                            field("args", TEXTS),
                            field("timeoutMs", $timeout),
                            field("statusMessage", $status),
                            field("onError", ON_ERROR),
                        ],
                        Others::Ignored,
                    ),
                ),
                (
                    "command",
                    Shape::Object(
                        &[
                            required("command", Shape::Filled),
                            field("enabled", Shape::Switch),
                            field("async", Shape::Switch),
                            field("shell", Shape::ShellChoice),
                            field("timeout", Shape::Positive),
                            field("timeoutMs", $timeout),
                            field("statusMessage", $status),
                            field("onError", ON_ERROR),
                        ],
                        Others::Ignored,
                    ),
                ),
            ],
        )
    };
}

const HOOK: Shape = action!(Shape::Positive, Shape::Filled);
const PLUGIN_HOOK: Shape = action!(Shape::PositiveWhole, Shape::Text);

/// A hook group with an optional match condition and at least one action.
const GROUP: Shape = Shape::Object(
    &[
        field("matcher", Shape::Text),
        required("hooks", Shape::List(&HOOK, 1)),
    ],
    Others::Refused,
);

const GROUPS: Shape = Shape::List(&GROUP, 0);

const EVENTS: &[Field] = &[
    field("SessionStart", GROUPS),
    field("UserPromptSubmit", GROUPS),
    field("PreToolUse", GROUPS),
    field("PermissionRequest", GROUPS),
    field("PostToolUse", GROUPS),
    field("PostToolUseFailure", GROUPS),
    field("Stop", GROUPS),
];

/// The entire `hooks` section. Events must appear under `events`. An unknown event name invalidates
/// the entire file.
pub(in super::super) const HOOKS: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("timeoutMs", Shape::Positive),
        field("maxOutputBytes", Shape::Positive),
        field("events", Shape::Object(EVENTS, Others::Refused)),
    ],
    Others::Refused,
);

/// Checks whether the event is supported.
pub(super) fn event(name: &str) -> bool {
    EVENTS.iter().any(|event| event.name == name)
}

/// Checks only the group's own fields. Actions are evaluated individually.
pub(super) fn group(group: &Value, plugin: bool) -> bool {
    group.as_object().is_some_and(|fields| {
        fields.iter().all(|(key, value)| match key.as_str() {
            "matcher" => value.is_string(),
            "hooks" => true,
            _ => plugin,
        })
    })
}

/// Checks whether an action matches the format of its file.
pub(super) fn valid(action: &Value, plugin: bool) -> bool {
    fits(
        action,
        if plugin { &PLUGIN_HOOK } else { &HOOK },
        &mut Vec::new(),
    )
}
