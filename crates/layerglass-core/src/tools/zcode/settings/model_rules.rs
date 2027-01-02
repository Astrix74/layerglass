//! Settings for one model in the personal model file. Smart rules specify only fields to change.
//! Manual rules must specify every field ZCode lets users edit. Any error makes ZCode reject the
//! entire file. For a `map` expression, this check only requires nonempty text. ZCode decides
//! whether the expression can run.
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/shared/src/model-config.ts>
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/provider/src/config/manual-model-config.ts>
use crate::format::shape::{Field, Others, Shape, field, required};
use serde_json::Value;
use std::collections::HashSet;

/// The two sets of rules in `modelConfigRules`.
pub(super) const RULES: Shape = Shape::Object(
    &[
        required(
            "providerModelRules",
            Shape::List(
                &Shape::Object(
                    &[PROVIDER, MODEL, required("config", SMART)],
                    Others::Refused,
                ),
                0,
            ),
        ),
        required(
            "manualProviderModelRules",
            Shape::List(
                &Shape::Object(
                    &[PROVIDER, MODEL, required("config", MANUAL)],
                    Others::Refused,
                ),
                0,
            ),
        ),
    ],
    Others::Refused,
);

const PROVIDER: Field = required("providerId", Shape::Filled);
const MODEL: Field = required("modelId", Shape::Filled);
const SWITCH: Shape = Shape::Nullable(&Shape::Switch);
const WHOLE: Shape = Shape::Nullable(&Shape::PositiveWhole);
const EXPRESSION: Shape = Shape::Nullable(&Shape::Filled);
const LEVELS: Shape = Shape::List(&Shape::Filled, 1);

/// Smart rule settings. Every field can be omitted or cleared.
const SMART: Shape = Shape::Object(
    &[
        field("enabled", SWITCH),
        field("properties", Shape::Nullable(&SMART_PROPERTIES)),
        field("optionSpecs", Shape::Nullable(&SMART_OPTIONS)),
    ],
    Others::Refused,
);
const SMART_PROPERTIES: Shape = Shape::Object(
    &[
        field("requiresMfjsToolSchema", SWITCH),
        field("contextWindow", WHOLE),
        field(
            "inputFormat",
            Shape::Nullable(&Shape::Object(
                &[
                    field("supportsText", SWITCH),
                    field("supportsImage", SWITCH),
                    field("supportsVideo", SWITCH),
                    field("supportsAudio", SWITCH),
                    field("supportsPdf", SWITCH),
                ],
                Others::Refused,
            )),
        ),
        field(
            "outputFormat",
            Shape::Nullable(&Shape::Object(
                &[field("supportsText", SWITCH)],
                Others::Refused,
            )),
        ),
        field("supportsToolCall", SWITCH),
        field("supportsJsonSchemaOutput", SWITCH),
        field("supportsNativeWebSearch", SWITCH),
        field("supportsMidConversationSystem", SWITCH),
    ],
    Others::Refused,
);
const SMART_OPTIONS: Shape = Shape::Object(
    &[
        field(
            "reasoningLevel",
            Shape::Nullable(&Shape::Object(
                &[
                    field("values", Shape::Nullable(&LEVELS)),
                    field("map", EXPRESSION),
                ],
                Others::Refused,
            )),
        ),
        field(
            "maxOutputTokens",
            Shape::Nullable(&Shape::Object(
                &[field("max", WHOLE), field("map", EXPRESSION)],
                Others::Refused,
            )),
        ),
    ],
    Others::Refused,
);

/// Manual rule settings. ZCode converts the last two formats saved by older editors when it reads
/// them.
/// <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/provider-node/src/provider-config-file-codec.ts>
const MANUAL: Shape = Shape::OneOf(&[
    Shape::Object(
        &[
            field("enabled", SWITCH),
            required(
                "properties",
                Shape::Object(
                    &[CONTEXT, JSON_OUTPUT, WEB_SEARCH, MID_SYSTEM, MANUAL_INPUT],
                    Others::Refused,
                ),
            ),
            required("optionSpecs", MANUAL_OPTIONS),
        ],
        Others::Refused,
    ),
    Shape::Object(
        &[
            field("enabled", SWITCH),
            required(
                "properties",
                Shape::Object(
                    &[
                        CONTEXT,
                        JSON_OUTPUT,
                        WEB_SEARCH,
                        MID_SYSTEM,
                        MANUAL_INPUT,
                        MFJS_SCHEMA,
                    ],
                    Others::Refused,
                ),
            ),
            required("optionSpecs", MANUAL_OPTIONS),
        ],
        Others::Refused,
    ),
    Shape::Object(
        &[
            field("enabled", SWITCH),
            required("properties", COMPLETE_PROPERTIES),
            required("optionSpecs", COMPLETE_OPTIONS),
        ],
        Others::Refused,
    ),
]);
const CONTEXT: Field = required("contextWindow", Shape::PositiveWhole);
const JSON_OUTPUT: Field = required("supportsJsonSchemaOutput", Shape::Switch);
const WEB_SEARCH: Field = required("supportsNativeWebSearch", Shape::Switch);
const MID_SYSTEM: Field = required("supportsMidConversationSystem", Shape::Switch);
const MFJS_SCHEMA: Field = required("requiresMfjsToolSchema", Shape::Switch);
const IMAGE: Field = required("supportsImage", Shape::Switch);
const VIDEO: Field = required("supportsVideo", Shape::Switch);
const PDF: Field = required("supportsPdf", Shape::Switch);
const TEXT: Field = required("supportsText", Shape::Switch);
const MANUAL_INPUT: Field = required(
    "inputFormat",
    Shape::Object(&[IMAGE, VIDEO, PDF], Others::Refused),
);
const REASONING: Field = required(
    "reasoningLevel",
    Shape::Object(
        &[required("values", LEVELS), required("map", Shape::Filled)],
        Others::Refused,
    ),
);
const MANUAL_OPTIONS: Shape = Shape::Object(
    &[
        REASONING,
        required(
            "maxOutputTokens",
            Shape::Object(&[required("max", Shape::PositiveWhole)], Others::Refused),
        ),
    ],
    Others::Refused,
);
const COMPLETE_PROPERTIES: Shape = Shape::Object(
    &[
        CONTEXT,
        JSON_OUTPUT,
        WEB_SEARCH,
        MID_SYSTEM,
        MFJS_SCHEMA,
        required("supportsToolCall", Shape::Switch),
        required(
            "inputFormat",
            Shape::Object(
                &[
                    TEXT,
                    IMAGE,
                    VIDEO,
                    required("supportsAudio", Shape::Switch),
                    PDF,
                ],
                Others::Refused,
            ),
        ),
        required("outputFormat", Shape::Object(&[TEXT], Others::Refused)),
    ],
    Others::Refused,
);
const COMPLETE_OPTIONS: Shape = Shape::Object(
    &[
        REASONING,
        required(
            "maxOutputTokens",
            Shape::Object(
                &[
                    required("max", Shape::PositiveWhole),
                    required("map", Shape::Filled),
                ],
                Others::Refused,
            ),
        ),
    ],
    Others::Refused,
);

/// Locates a structurally valid rule in `modelConfigRules` that ZCode still rejects. Reasons
/// include blank or duplicate reasoning levels and a mix of smart and manual rules for the same
/// model.
pub(super) fn contradiction(rules: &Value) -> Option<Vec<String>> {
    let mut smart = HashSet::new();
    for group in ["providerModelRules", "manualProviderModelRules"] {
        for (n, rule) in rules[group].as_array()?.iter().enumerate() {
            let model = (rule["providerId"].as_str(), rule["modelId"].as_str());
            if group == "providerModelRules" {
                smart.insert(model);
            } else if smart.contains(&model) {
                return Some(vec![group.to_owned(), n.to_string()]);
            }
            let levels = &rule["config"]["optionSpecs"]["reasoningLevel"]["values"];
            let mut seen = HashSet::new();
            let distinct = levels
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .all(|level| !level.trim().is_empty() && seen.insert(level));
            if !distinct {
                let inner = ["config", "optionSpecs", "reasoningLevel", "values"];
                let mut path = vec![group.to_owned(), n.to_string()];
                path.extend(inner.map(str::to_owned));
                return Some(path);
            }
        }
    }
    None
}
