//! Validates the personal model file separately. Providers and defaults are decoded together, so
//! one structural error invalidates the whole file.
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/provider-node/src/provider-config-file-codec.ts>
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/provider/src/config/rule-data-schema.ts>
use super::model_rules;
use crate::format::shape::{Others, Shape, field, fits, required};
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{Discovery, Fact, json::Document};
use serde_json::Value;
use std::collections::HashSet;

const DEFAULT_MODEL: &str = "/config/defaultModelSelection";
const RULES: &str = "/config/providerConfigRules/providerRules";
const IDS: Shape = Shape::List(&Shape::Filled, 0);
const CONFIG: Shape = Shape::Object(
    &[
        required("schemaVersion", Shape::Whole(1, 1)),
        required(
            "config",
            Shape::Object(
                &[
                    field("providerOrder", IDS),
                    required(
                        "providerConfigRules",
                        Shape::Object(
                            &[required("providerRules", Shape::List(&Shape::Any, 0))],
                            Others::Refused,
                        ),
                    ),
                    required("modelConfigRules", model_rules::RULES),
                    field("defaultModelSelection", Shape::Any),
                ],
                Others::Refused,
            ),
        ),
    ],
    Others::Refused,
);

const PROVIDER: Shape = Shape::Object(
    &[
        required("providerId", Shape::Filled),
        field("templateId", Shape::Any),
        field("providerName", Shape::Any),
        field("enabled", Shape::Switch),
        required("config", Shape::Object(&[], Others::Ignored)),
    ],
    Others::Refused,
);
const LOGO: Shape = Shape::Object(
    &[
        required("type", Shape::Word(&["builtin"])),
        required("key", Shape::Filled),
    ],
    Others::Refused,
);
const SELECTION: Shape = Shape::Object(
    &[
        required("providerId", Shape::Filled),
        required("modelId", Shape::Filled),
        field(
            "options",
            Shape::Object(&[field("reasoningLevel", Shape::Filled)], Others::Refused),
        ),
    ],
    Others::Refused,
);

/// Provider rules can specify just the fields that differ from the template. The personal file can
/// store incomplete addresses.
/// <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/provider/src/config/provider-data-schema.ts>
fn provider(rule: &Value) -> bool {
    let Some(id) = rule.get("providerId").and_then(Value::as_str) else {
        return false;
    };
    if id.is_empty() || !fits(rule, &PROVIDER, &mut Vec::new()) {
        return false;
    }
    for key in ["templateId", "providerName"] {
        if !rule[key].is_null() && !fits(&rule[key], &Shape::Filled, &mut Vec::new()) {
            return false;
        }
    }
    let config = &rule["config"];
    if id.starts_with("account:") && config.get("access").is_some() {
        return false;
    }
    config.as_object().is_some_and(|fields| {
        fields.iter().all(|(key, value)| {
            let shape = match key.as_str() {
                "group" => Shape::Word(&["standard-personal"]),
                "visibility" => Shape::Word(&["hidden", "visible"]),
                "logo" => LOGO,
                "access" => return value.is_null() || access(value),
                "api" => return value.is_null() || api(value),
                "personalModelIds" | "modelOrder" => IDS,
                _ => return false,
            };
            value.is_null() || fits(value, &shape, &mut Vec::new())
        })
    })
}

/// The fields allowed for each authentication method, API key or account.
fn access(value: &Value) -> bool {
    let Some(fields) = value.as_object() else {
        return false;
    };
    let account = match value["type"].as_str() {
        Some("api-key" | "zhipu-coding-plan-api-key") => false,
        Some("zhipu-account") => true,
        _ => return false,
    };
    fields.iter().all(|(key, v)| match (account, key.as_str()) {
        (_, "type") => true,
        (false, "apiKey") => v.is_null() || v.is_string(),
        (false, "apiKeyManagementUrl") => v.is_null() || fits(v, &Shape::Address, &mut Vec::new()),
        (true, "accountType") => v.is_null() || matches!(v.as_str(), Some("bigmodel" | "zai")),
        (true, "entitled") => v.is_null() || v.is_boolean(),
        (true, "mode") => {
            v.is_null()
                || matches!(
                    v.as_str(),
                    Some(
                        "start-plan"
                            | "individual-coding-plan"
                            | "team-coding-plan"
                            | "off-peak"
                            | "highspeed"
                    )
                )
        }
        _ => false,
    })
}

/// A provider connection can inherit or clear individual fields.
fn api(value: &Value) -> bool {
    value.as_object().is_some_and(|fields| {
        fields.iter().all(|(key, v)| match key.as_str() {
            "baseUrl" => v.is_null() || v.is_string(),
            "headers" => v.is_null() || fits(v, &Shape::Map(&Shape::Text), &mut Vec::new()),
            "type" => {
                v.is_null()
                    || matches!(
                        v.as_str(),
                        Some(
                            "anthropic-messages"
                                | "openai-chat-completions"
                                | "openai-responses"
                                | "google-generative-ai"
                                | "google-interactions"
                        )
                    )
            }
            _ => false,
        })
    })
}

/// The default model requires two nonempty IDs. The reasoning level is optional.
/// <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/shared/src/model-selection.ts>
fn selection(value: &Value) -> bool {
    let nonblank = |v: &Value| v.as_str().is_some_and(|s| !s.trim().is_empty());
    fits(value, &SELECTION, &mut Vec::new())
        && nonblank(&value["modelId"])
        && nonblank(&value["providerId"])
        && value
            .pointer("/options/reasoningLevel")
            .is_none_or(nonblank)
}

/// Registers one item per provider and lists the default selection separately under model settings.
pub(in super::super) fn providers(scan: &mut Discovery<'_>, file: usize, doc: &Document) {
    let mut path = Vec::new();
    let mut structure = fits(&doc.data, &CONFIG, &mut path);
    if structure
        && let Some(inner) = model_rules::contradiction(&doc.data["config"]["modelConfigRules"])
    {
        structure = false;
        path = ["config", "modelConfigRules"].map(str::to_owned).to_vec();
        path.extend(inner);
    }
    let invalid = (State::Invalid, Reason::InvalidDeclaration);
    if !structure {
        let name = if path.is_empty() {
            scan.catalog.entry_name(file)
        } else {
            path.join(".")
        };
        scan.record(
            file,
            Fact::new(
                Category::Settings,
                &name,
                invalid.0,
                invalid.1,
                doc.at(&path),
            ),
        );
    }
    let rules = doc
        .data
        .pointer(RULES)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut seen = HashSet::new();
    let checks: Vec<_> = rules
        .iter()
        .map(|rule| provider(rule) && seen.insert(rule["providerId"].as_str()))
        .collect();
    let model = doc.data.pointer(DEFAULT_MODEL);
    let valid_model = model.is_none_or(selection);
    let accepted = structure && valid_model && checks.iter().all(|&ok| ok);
    let status = |valid: bool, disabled: bool| {
        if !valid {
            invalid
        } else if !accepted {
            (State::Disabled, Reason::InvalidSibling)
        } else if disabled {
            (State::Disabled, Reason::DeclaredHere)
        } else {
            (State::Selected, Reason::DeclaredHere)
        }
    };
    for (n, (rule, ok)) in rules.iter().zip(checks).enumerate() {
        let id = rule["providerId"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("providerRules");
        let (state, reason) = status(ok, rule["enabled"] == false);
        let at = doc.at_pointer(&format!("{RULES}/{n}"));
        if scan
            .record(file, Fact::new(Category::Providers, id, state, reason, at))
            .is_none()
        {
            return;
        }
    }
    if model.is_some() {
        let (state, reason) = status(valid_model, false);
        scan.record(
            file,
            Fact::new(
                Category::Models,
                "config.defaultModelSelection",
                state,
                reason,
                doc.at_pointer(DEFAULT_MODEL),
            ),
        );
    }
}
