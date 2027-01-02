//! Finds values Codex can't read. Codex reads the entire merged configuration into a fixed type. A
//! single type mismatch, unrecognized term, or missing required field invalidates the whole
//! configuration. The CLI won't start, and the desktop app falls back to defaults. See
//! <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core/src/config/mod.rs#L1770> and
//! <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/app-server/src/lib.rs#L585>.

/// Restrictions on combinations of network interception actions and hooks.
mod mitm;
/// The type and allowed values of each key.
mod shapes;
/// Keyboard shortcut syntax.
mod shortcut;

use self::shapes::ROOT;
use super::merge::Value;
use crate::format::json::{Json, Step};
use crate::format::shape::{expected, mismatches};
use crate::model::Expected;
use crate::sources::{ENTRY_LIMIT, versions};
use serde_json::Value as Plain;

#[cfg(test)]
#[path = "../../../../tests/unit/tools/codex/values.rs"]
mod tests;

/// A value Codex can't read. For a missing field, the value is the table that lacks the field.
pub(super) struct Refused<'v, 'a> {
    pub value: &'v Value<'a>,
    pub path: Vec<Step>,
    /// Values allowed here.
    pub expected: Vec<Expected>,
}

/// Checks whether all these rules apply to this version. Newer versions may recognize additional
/// terms and fields.
pub(in crate::tools::codex) fn verified(version: Option<&str>) -> bool {
    version.is_some_and(|version| versions::up_to(version, shapes::VERIFIED))
}

/// Checks the merged configuration. `version` identifies the CLI that reads the configuration and
/// is absent if the version can't be determined.
pub(super) fn refused<'v, 'a>(
    config: &'v Value<'a>,
    version: Option<&str>,
) -> Vec<Refused<'v, 'a>> {
    // For unverified versions, report only basic type errors from the shape table.
    let verified = verified(version);
    let data = plain(config);
    let mut found: Vec<_> = mismatches(&data, &ROOT, ENTRY_LIMIT)
        .into_iter()
        .filter_map(|mismatch| {
            let (value, path) = locate(config, &mismatch.path)?;
            let data = plain(value);
            // Codex also accepts an empty list in place of a table with no required fields.
            let table = || expected(&ROOT, &mismatch.path, &serde_json::json!({}));
            if data.as_array().is_some_and(Vec::is_empty) && table().is_empty() {
                return None;
            }
            let expected = if mismatch.unknown {
                vec![Expected::Absent]
            } else {
                expected(&ROOT, &mismatch.path, &data)
            };
            let certain = !mismatch.unknown
                && !data.is_object()
                && !expected.is_empty()
                && !expected.iter().any(|expected| same_type(expected, &data));
            (verified || certain).then_some(Refused {
                value,
                path,
                expected,
            })
        })
        .collect();
    let mut refuse = |names: &[&str], expected: Expected| {
        if let Some(value) = config.at(names) {
            found.push(Refused {
                value,
                path: names
                    .iter()
                    .map(|name| Step::Name((*name).into()))
                    .collect(),
                expected: vec![expected],
            });
        }
    };
    providers(config, verified, &mut refuse);
    combinations(config, &mut refuse);
    if verified {
        found.extend(shortcuts(config));
        found.extend(mitm::refused(config));
        // <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/config_toml.rs#L1053>
        let path = ["model_providers", "gcp", "credential_file"];
        if let Some(value) = config.at(&path)
            && value
                .as_str()
                .is_some_and(|s| !std::path::Path::new(s).is_absolute())
        {
            found.push(Refused {
                value,
                path: path.iter().map(|s| Step::Name((*s).into())).collect(),
                expected: Vec::new(),
            });
        }
    }
    found
}

/// If both the context and action are supported, returns the full path for validating the shortcut
/// and looking up its description.
pub(super) fn shortcut_path(context: &str, action: &str) -> Option<[String; 4]> {
    let names = ["tui", "keymap", context, action].map(str::to_owned);
    (!expected(&ROOT, &names, &Plain::Null).is_empty()).then_some(names)
}

/// Finds shortcuts Codex can't read. `tui.keymap` groups shortcuts by context. Each action
/// specifies one shortcut or several alternatives.
fn shortcuts<'v, 'a>(config: &'v Value<'a>) -> Vec<Refused<'v, 'a>> {
    let mut found = Vec::new();
    let contexts = config.at(&["tui", "keymap"]);
    for context in contexts.into_iter().flat_map(|keymap| &keymap.children) {
        for action in &context.children {
            let Some(names) = shortcut_path(context.name(), action.name()) else {
                continue;
            };
            let path: Vec<_> = names.into_iter().map(Step::Name).collect();
            let one = action.as_str().map(|_| (action, path.clone()));
            let several = action.children.iter().enumerate().map(|(n, value)| {
                let mut path = path.clone();
                path.push(Step::Place(n));
                (value, path)
            });
            let wrong = |(value, _): &(&Value, _)| {
                value
                    .as_str()
                    .is_some_and(|text| !shortcut::is_readable(text))
            };
            found.extend(
                one.into_iter()
                    .chain(several)
                    .filter(wrong)
                    .map(|(value, path)| Refused {
                        value,
                        path,
                        expected: vec![Expected::Shortcut],
                    }),
            );
        }
    }
    found
}

/// Only certain documented fields of built-in providers can change. Custom providers must have a
/// name. See
/// <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/config_toml.rs#L1023>.
fn providers(config: &Value, verified: bool, refuse: &mut impl FnMut(&[&str], Expected)) {
    const TABLE: &str = "model_providers";
    let Some(table) = config.get(TABLE) else {
        return;
    };
    for provider in table.children.iter().filter(|p| p.node.members().is_some()) {
        let id = provider.name();
        let changeable: &[&str] = match id {
            "ollama" | "lmstudio" => {
                refuse(&[TABLE, id], Expected::Absent);
                continue;
            }
            "gcp" => continue,
            "openai" => &["model_catalog_url"],
            "amazon-bedrock" | "amazon-bedrock-runtime" => {
                &["base_url", "auth", "aws", "http_headers"]
            }
            _ => {
                let named = |name: &Value| name.as_str().is_none_or(|name| !name.trim().is_empty());
                if !provider.get("name").is_some_and(named) {
                    let name = "name".to_owned();
                    refuse(&[TABLE, id], Expected::Field { name });
                }
                if provider.get("aws").is_some() {
                    refuse(&[TABLE, id, "aws"], Expected::Absent);
                }
                continue;
            }
        };
        for field in provider.children.iter().filter(|_| verified) {
            let path = [TABLE, id, field.name()].map(str::to_owned);
            // Setting a field to its default is equivalent to omitting it. Unknown keys are
            // ignored.
            let unchanged = field.boolean() == Some(false)
                || matches!(field.as_str(), Some("" | "responses"))
                || expected(&ROOT, &path, &Plain::Null).is_empty();
            if !unchanged && !changeable.contains(&field.name()) {
                refuse(&[TABLE, id, field.name()], Expected::Absent);
            }
        }
    }
}

/// Each active layer's filters must be readable on their own. Preserves error locations even when a
/// higher layer overrides the value. See
/// <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/shell_environment_policy.rs#L92>.
pub(super) fn shell_errors(files: &super::Files) -> Vec<(Value<'_>, Vec<Step>)> {
    const POLICY: &str = "shell_environment_policy";
    let mut errors = Vec::new();
    for layer in files.layers.iter().filter(|l| l.keys.includes(POLICY)) {
        let Some(file) = &layer.opened else { continue };
        let Some(read) = file.json() else {
            continue;
        };
        let Some(node) = read.node.get(POLICY) else {
            continue;
        };
        let policy = Value::read(&std::rc::Rc::new(read), node, layer.source);
        let Some(filters) = policy.get("filters") else {
            continue;
        };
        let step = |key: &str| Step::Name(key.to_owned());
        for key in ["exclude", "include_only"] {
            if let Some(value) = policy.get(key) {
                errors.push((value.clone(), vec![step(POLICY), step(key)]));
            }
        }
        let mut seen = std::collections::BTreeSet::new();
        if filters.node.members().is_some() {
            for field in &filters.children {
                if !seen.insert(field.name().to_lowercase()) {
                    errors.push((
                        field.clone(),
                        vec![step(POLICY), step("filters"), step(field.name())],
                    ));
                }
            }
        }
    }
    errors
}

/// Multiple workspace IDs must be written as a list. See
/// <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/config_toml.rs#L115>.
fn combinations(config: &Value, refuse: &mut impl FnMut(&[&str], Expected)) {
    const WORKSPACE: &str = "forced_chatgpt_workspace_id";
    let several = |ids: &Value| ids.as_str().is_some_and(|ids| ids.contains(','));
    if config.get(WORKSPACE).is_some_and(several) {
        refuse(&[WORKSPACE], Expected::List);
    }
}

/// Converts a value to a form the field table can validate.
pub(in crate::tools::codex) fn plain(value: &Value) -> Plain {
    if let Some(text) = value.as_str() {
        return Plain::from(text);
    }
    match &value.node.value {
        Json::Null | Json::String(_) => Plain::Null,
        Json::Bool(on) => Plain::from(*on),
        Json::Number(written) => number(written),
        Json::Array(_) => value.children.iter().map(plain).collect(),
        Json::Object(_) => {
            let members = value.children.iter();
            members.map(|v| (v.name().to_owned(), plain(v))).collect()
        }
    }
}

/// Parses TOML numbers, including underscores and hexadecimal, octal, and binary notation.
fn number(written: &str) -> Plain {
    let digits = written.replace('_', "");
    let whole = [("0x", 16), ("0o", 8), ("0b", 2)]
        .into_iter()
        .find_map(|(prefix, radix)| Some((digits.strip_prefix(prefix)?, radix)))
        .map_or_else(
            || digits.parse(),
            |(digits, radix)| i64::from_str_radix(digits, radix),
        );
    match whole {
        Ok(whole) => Plain::from(whole),
        // JSON has no infinity or NaN. Use null so the numeric shape rejects them.
        Err(_) => digits.parse::<f64>().map_or(Plain::Null, Plain::from),
    }
}

/// Follows key names and indices to the merged value, recording each step along the way.
fn locate<'v, 'a>(config: &'v Value<'a>, path: &[String]) -> Option<(&'v Value<'a>, Vec<Step>)> {
    let mut value = config;
    let mut steps = Vec::new();
    for key in path {
        (value, _) = if value.node.members().is_some() {
            (value.get(key)?, steps.push(Step::Name(key.clone())))
        } else {
            let n = key.parse().ok()?;
            (value.children.get(n)?, steps.push(Step::Place(n)))
        };
    }
    Some((value, steps))
}

/// Checks whether the supplied value has the expected type. If the types match, the error lies in
/// the value itself.
fn same_type(expected: &Expected, value: &Plain) -> bool {
    match expected {
        Expected::Switch => value.is_boolean(),
        Expected::Text | Expected::Word { .. } | Expected::Shortcut => value.is_string(),
        Expected::Number
        | Expected::Positive
        | Expected::Between { .. }
        | Expected::Whole { .. } => value.is_number(),
        Expected::List => value.is_array(),
        Expected::Table | Expected::Field { .. } => value.is_object(),
        Expected::Absent => false,
    }
}
