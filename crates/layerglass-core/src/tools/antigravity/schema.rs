//! Field definitions for the personal `settings.json` file, from the official JSON Schema. Invalid
//! settings revert to their defaults without affecting the others. Unknown keys stay in the file
//! but have no effect. See <https://antigravity.google/schemas/v1/settings.json> and
//! <https://antigravity.google/docs/settings/>.
use crate::format::shape::{Field, Others, Shape, field, fits, required};
use serde_json::Value;

const TEXTS: Shape = Shape::List(&Shape::Text, 0);

const LOUDEST: i64 = 100;

const PERMISSIONS: Shape = Shape::Object(
    &[
        field("allow", TEXTS),
        field("ask", TEXTS),
        field("deny", TEXTS),
    ],
    Others::Ignored,
);

/// The custom status line script. A boolean setting leaves no script to run.
const STATUS_LINE: Shape = Shape::OneOf(&[
    Shape::Switch,
    Shape::Object(
        &[
            field("type", Shape::Word(&["command"])),
            field("command", Shape::Text),
            field("padding", Shape::Count),
            field("enabled", Shape::Switch),
            field("stack_with_default", Shape::Switch),
        ],
        Others::Ignored,
    ),
]);

const TITLE: Shape = Shape::OneOf(&[
    Shape::Switch,
    Shape::Object(
        &[
            field("type", Shape::Word(&["command"])),
            field("command", Shape::Text),
            field("enabled", Shape::Switch),
        ],
        Others::Ignored,
    ),
]);

/// Models added when using a Gemini API key.
const CUSTOM_MODELS: Shape = Shape::Object(
    &[field(
        "customModels",
        Shape::Map(&Shape::Object(
            &[
                required("modelName", Shape::Text),
                field("label", Shape::Text),
                field("maxTokens", Shape::PositiveWhole),
                field(
                    "modelFeatures",
                    Shape::Object(
                        &[
                            field("supportsImages", Shape::Switch),
                            field("supportsVideo", Shape::Switch),
                            field("supportsPdf", Shape::Switch),
                            field("supportsAudio", Shape::Switch),
                            field("supportsToolCalls", Shape::Switch),
                            field("supportsThinking", Shape::Switch),
                            field("zeroShotCapable", Shape::Switch),
                        ],
                        Others::Ignored,
                    ),
                ),
                // The official schema omits these two fields. Their types come from testing
                // different values with CLI 1.6.4.
                field("maxOutputTokens", Shape::PositiveWhole),
                field("thinkingLevel", Shape::Text),
                field("toolFormatterType", Shape::Text),
                field("apiProvider", Shape::Text),
                field("modelId", Shape::Text),
            ],
            Others::Ignored,
        )),
    )],
    Others::Ignored,
);

/// Voice preferences. The old `live` key uses the same format.
const VOICE: Shape = Shape::Object(
    &[
        field("voiceMode", Shape::Word(&["auto", "live", "dictation"])),
        field("voice", Shape::Text),
        field("fullDuplex", Shape::Switch),
        field("volume", Shape::Whole(0, LOUDEST)),
        field("playbackSpeed", Shape::Between(0.0, f64::MAX)),
    ],
    Others::Ignored,
);

const SETTINGS: &[Field] = &[
    field(
        "agentMode",
        Shape::Word(&["", "accept-edits", "auto", "plan"]),
    ),
    field("agentViewOnStart", Shape::Switch),
    field("allowNonWorkspaceAccess", Shape::Switch),
    field(
        "altScreenMode",
        Shape::Word(&["default", "always", "never"]),
    ),
    field(
        "artifactReviewPolicy",
        Shape::Word(&["asks-for-review", "agent-decides", "always-proceed"]),
    ),
    field("clearScrollbackOnResize", Shape::Switch),
    // Custom theme names are also valid alongside the built-in names.
    field("colorScheme", Shape::Filled),
    field("copyOnSelect", Shape::Switch),
    field("customModelsConfig", CUSTOM_MODELS),
    field("darkColorScheme", Shape::Filled),
    field("disableSlashCommands", Shape::Switch),
    field("editor", Shape::Text),
    field("editorMode", Shape::Word(&["default", "vim"])),
    field("enableTerminalSandbox", Shape::Switch),
    field(
        "gcp",
        Shape::Object(
            &[
                field("project", Shape::Text),
                field("location", Shape::Word(&["global", "us", "eu"])),
            ],
            Others::Ignored,
        ),
    ),
    field("hideActiveItems", Shape::Switch),
    field("historySize", Shape::Whole(-1, i64::MAX)),
    field("lightColorScheme", Shape::Filled),
    field("live", VOICE),
    field("model", Shape::Text),
    field("modelProvider", Shape::Word(&["", "gemini"])),
    field("notifications", Shape::Switch),
    field(
        "orchestrator",
        Shape::Object(
            &[
                field("planner", Shape::Text),
                field("executor", Shape::Text),
            ],
            Others::Ignored,
        ),
    ),
    field("permissions", PERMISSIONS),
    field("pickerGrouping", Shape::Word(&["none", "grouped"])),
    field(
        "queuedMessages",
        Shape::Word(&["queue", "send-immediately"]),
    ),
    field(
        "runningLightSpeed",
        Shape::Word(&["fast", "medium", "slow", "off"]),
    ),
    field(
        "sandboxProxy",
        Shape::Object(
            &[field(
                "http",
                Shape::Object(
                    &[
                        field("address", Shape::Text),
                        field("certFile", Shape::Text),
                        field("username", Shape::Text),
                        field("password", Shape::Text),
                    ],
                    Others::Ignored,
                ),
            )],
            Others::Ignored,
        ),
    ),
    field(
        "sharedServer",
        Shape::Word(&["off", "attach", "auto-start"]),
    ),
    field("showFeedbackSurvey", Shape::Switch),
    // The official settings schema omits this key and `terminalTitle`. Their types and allowed
    // values come from testing different inputs with CLI 1.6.4.
    field("showHeadlessSessions", Shape::Switch),
    field("showThinking", Shape::Switch),
    field("showTips", Shape::Switch),
    field("statusLine", STATUS_LINE),
    field(
        "terminalTitle",
        Shape::List(&Shape::Word(&["status", "session", "project"]), 0),
    ),
    field("title", TITLE),
    field(
        "toolPermission",
        Shape::Word(&[
            "request-review",
            "proceed-in-sandbox",
            "always-proceed",
            "strict",
        ]),
    ),
    field("trustedWorkspaces", TEXTS),
    field(
        "usageIndicators",
        Shape::List(&Shape::Word(&["context", "quota", "reset"]), 0),
    ),
    field("useG1Credits", Shape::Switch),
    field("useTerminalCursor", Shape::Switch),
    field("verbosity", Shape::Word(&["high", "medium", "low"])),
    field("vimInsertFirst", Shape::Switch),
    field("voice", VOICE),
];

/// Looks up a setting's type one path segment at a time. A model name can match any entry in the
/// map.
fn child(shape: Shape, name: &str) -> Option<Shape> {
    match shape {
        Shape::Object(fields, _) => fields.iter().find(|f| f.name == name).map(|f| f.shape),
        Shape::Map(item) => Some(*item),
        Shape::OneOf(choices) => choices.iter().find_map(|&choice| child(choice, name)),
        _ => None,
    }
}

/// Checks the type and range of a single row. Called only for officially documented keys.
pub(super) fn valid(path: &[&str], value: &Value, settings: &Value) -> bool {
    let shape = path
        .iter()
        .try_fold(Shape::Object(SETTINGS, Others::Ignored), |shape, key| {
            child(shape, key)
        });
    if !shape.is_some_and(|shape| fits(value, &shape, &mut Vec::new())) {
        return false;
    }
    match path {
        ["sandboxProxy", "http", field] => {
            let other = match *field {
                "address" => "certFile",
                "certFile" => "address",
                "username" => "password",
                "password" => "username",
                _ => return true,
            };
            settings["sandboxProxy"]["http"].get(other).is_some()
        }
        ["customModelsConfig", "customModels", _] => value["modelName"]
            .as_str()
            .and_then(|name| name.strip_prefix("gemini-api://"))
            .and_then(|name| name.split_once("/models/"))
            .is_some_and(|(base, model)| !base.is_empty() && !model.is_empty()),
        ["usageIndicators"] => {
            let items = value.as_array().map_or(&[][..], Vec::as_slice);
            items
                .iter()
                .enumerate()
                .all(|(n, item)| !items[..n].contains(item))
        }
        _ => true,
    }
}

/// Permission rules must use the action(target) format. The CLI skips individual strings it can't
/// parse. See <https://antigravity.google/schemas/v1/settings.json#/$defs/permissionRule>.
pub(super) fn permission(rule: &Value) -> bool {
    rule.as_str()
        .and_then(|text| text.split_once('('))
        .is_some_and(|(action, target)| {
            matches!(
                action,
                "command"
                    | "read_file"
                    | "write_file"
                    | "read_url"
                    | "execute_url"
                    | "mcp"
                    | "unsandboxed"
            ) && target.ends_with(')')
        })
}
