//! Validates ZCode configuration files. The command-line client checks the entire file against a
//! strict schema and ignores it all on any mismatch. The same check runs here before settings,
//! hooks, and switches are interpreted. MCP servers are the exception. The `mcp` module discards
//! invalid declarations individually.
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/config/schema.ts>
use super::hooks::HOOKS;
use crate::format::shape::{Field, Others, Shape, field, fits, required};
use serde_json::Value;

pub(super) const TEXTS: Shape = Shape::List(&Shape::Text, 0);
const FILLED_TEXTS: Shape = Shape::List(&Shape::Filled, 0);
const TEXT_MAP: Shape = Shape::Map(&Shape::Text);

/// Setting `enable` to `false` disables the skill or command at the given path. For path switches,
/// `skills` uses only absolute keys. `skill` and `command` also accept relative keys.
const TOGGLE: Shape = Shape::Object(&[field("enable", Shape::Switch)], Others::Ignored);

/// A plugin marketplace source. The `source` field determines which fields are required.
const MARKETPLACE: Shape = Shape::Tagged(
    "source",
    &[
        (
            "url",
            Shape::Object(
                &[required("url", Shape::Filled), field("headers", TEXT_MAP)],
                Others::Refused,
            ),
        ),
        (
            "github",
            Shape::Object(
                &[
                    required("repo", Shape::Filled),
                    field("ref", Shape::Filled),
                    field("path", Shape::Filled),
                    field("sparsePaths", FILLED_TEXTS),
                ],
                Others::Refused,
            ),
        ),
        (
            "git",
            Shape::Object(
                &[
                    required("url", Shape::Filled),
                    field("ref", Shape::Filled),
                    field("path", Shape::Filled),
                    field("sparsePaths", FILLED_TEXTS),
                ],
                Others::Refused,
            ),
        ),
        (
            "npm",
            Shape::Object(&[required("package", Shape::Filled)], Others::Refused),
        ),
        (
            "file",
            Shape::Object(&[required("path", Shape::Filled)], Others::Refused),
        ),
        (
            "directory",
            Shape::Object(&[required("path", Shape::Filled)], Others::Refused),
        ),
    ],
);

/// The `mcp` section only needs to be an object. The `mcp` module checks each server separately.
const MCP: Shape = Shape::Object(&[], Others::Ignored);

/// Known user configuration keys and the value shapes used to validate settings.
const PERSONAL: &[Field] = &[
    field("$schema", Shape::Text),
    field(
        "modelStream",
        Shape::Object(&[field("idleTimeoutMs", Shape::Positive)], Others::Ignored),
    ),
    field(
        "permission",
        Shape::Object(
            &[
                field(
                    "mode",
                    Shape::Word(&["plan", "build", "edit", "yolo", "guarded", "auto"]),
                ),
                field("allowedTools", TEXTS),
                field("disallowedTools", TEXTS),
                field("autoApproveHighRisk", Shape::Switch),
                field("allowMediumRiskInAuto", Shape::Switch),
            ],
            Others::Ignored,
        ),
    ),
    field(
        "storage",
        Shape::Object(
            &[
                field("dir", Shape::Filled),
                field("sessionDbPath", Shape::Filled),
            ],
            Others::Ignored,
        ),
    ),
    field(
        "network",
        Shape::Object(
            &[
                field("httpProxy", Shape::Filled),
                field("noProxy", Shape::Filled),
                field("caCertFile", Shape::Filled),
                field("timeout", Shape::Positive),
            ],
            Others::Ignored,
        ),
    ),
    field(
        "features",
        Shape::Object(
            &[
                field("compact", Shape::Switch),
                field("rewind", Shape::Switch),
                field("subagent", Shape::Switch),
                field("memory", Shape::Switch),
                field("skill", Shape::Switch),
                field("mcp", Shape::Switch),
            ],
            Others::Ignored,
        ),
    ),
    field(
        "memory",
        Shape::Object(&[field("use", Shape::Switch)], Others::Ignored),
    ),
    field("mcp", MCP),
    field(
        "plugins",
        Shape::Object(
            &[
                field("enabled", Shape::Switch),
                field("dirs", FILLED_TEXTS),
                field("enabledPlugins", Shape::Map(&Shape::Switch)),
                field(
                    "extraKnownMarketplaces",
                    Shape::Map(&Shape::Object(
                        &[required("source", MARKETPLACE)],
                        Others::Refused,
                    )),
                ),
                field("options", Shape::Map(&Shape::Map(&Shape::Scalar))),
                field("suppressedBuiltins", FILLED_TEXTS),
            ],
            Others::Ignored,
        ),
    ),
    field(
        "skills",
        Shape::Object(
            &[
                field("enabled", Shape::Switch),
                field("includeInstructions", Shape::Switch),
                field("metadataBudget", Shape::Positive),
                field("roots", TEXTS),
            ],
            Others::Shaped(&TOGGLE),
        ),
    ),
    field("skill", Shape::Map(&TOGGLE)),
    field("command", Shape::Map(&TOGGLE)),
    field(
        "logging",
        Shape::Object(
            &[
                field("level", Shape::Word(&["debug", "info", "warn", "error"])),
                field("format", Shape::Word(&["text", "json"])),
            ],
            Others::Ignored,
        ),
    ),
    field(
        "ui",
        Shape::Object(
            &[
                field("locale", Shape::Word(&["auto", "en-US", "zh-CN"])),
                field("theme", Shape::Word(&["auto", "dark", "light"])),
            ],
            Others::Ignored,
        ),
    ),
    field(
        "toolConcurrency",
        Shape::Object(&[field("maxConcurrency", Shape::Positive)], Others::Ignored),
    ),
    field(
        "modelAnomalyGuard",
        Shape::Object(
            &[
                field("toolCallWarningThreshold", Shape::PositiveWhole),
                field("repeatedToolCallWarningThreshold", Shape::PositiveWhole),
                field("maxBudgetWarningsPerTurn", Shape::Count),
                field("repeatedToolResultWarningThreshold", Shape::Count),
                field("repetitionLoopMaxResends", Shape::Count),
            ],
            Others::Ignored,
        ),
    ),
    field("hooks", HOOKS),
];

/// Keys validated in project configuration. Other keys are removed before validation, so errors in
/// them can't invalidate the file. A malformed `plugins.dirs` counts as absent.
const PROJECT: &[Field] = &[
    field("mcp", MCP),
    field("hooks", HOOKS),
    field("skill", Shape::Map(&TOGGLE)),
    field("command", Shape::Map(&TOGGLE)),
    field(
        "plugins",
        Shape::Object(
            &[field("enabledPlugins", Shape::Map(&Shape::Switch))],
            Others::Ignored,
        ),
    ),
    // `valid` checks only absolute path keys under `skills` in project files.
    field("skills", Shape::Object(&[], Others::Ignored)),
];

/// Returns the shape used to validate this location. Project configuration filters out keys under
/// `skills` that aren't absolute paths before validation.
pub(super) fn shape(path: &[&str], project: bool) -> Option<Shape> {
    if let ["skills", key] = path
        && project
        && absolute(key)
    {
        return Some(TOGGLE);
    }
    let fields = if project { PROJECT } else { PERSONAL };
    let mut shape = Shape::Object(fields, Others::Ignored);
    for key in path {
        shape = match shape {
            Shape::Map(item) => *item,
            Shape::Object(fields, others) => match fields.iter().find(|f| f.name == *key) {
                Some(field) => field.shape,
                None => match others {
                    Others::Shaped(item) => *item,
                    _ => return None,
                },
            },
            _ => return None,
        };
    }
    Some(shape)
}

/// Checks whether a skill or command switch uses an absolute path. Accepts Windows drive letters
/// because projects can share configuration across systems.
pub(super) fn absolute(key: &str) -> bool {
    let drive = key.as_bytes();
    key.starts_with(['/', '\\'])
        || drive.len() > 2
            && drive[0].is_ascii_alphabetic()
            && drive[1] == b':'
            && matches!(drive[2], b'\\' | b'/')
}

/// Uses the same fields to validate the entire file and individual entries. Additional plugin
/// marketplaces require nonempty names.
pub(super) fn valid(data: &Value, project: bool) -> bool {
    let fields = if project { PROJECT } else { PERSONAL };
    if !fits(
        data,
        &Shape::Object(fields, Others::Ignored),
        &mut Vec::new(),
    ) {
        return false;
    }
    if project {
        return data
            .get("skills")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .all(|(key, value)| !absolute(key) || fits(value, &TOGGLE, &mut Vec::new()));
    }
    data.pointer("/plugins/extraKnownMarketplaces/").is_none()
}
