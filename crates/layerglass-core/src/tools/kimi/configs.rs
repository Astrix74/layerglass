//! Validates user configuration by section. Overlays administrator configuration in file order
//! before validating it.
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/app/managedPolicy/managedPolicyService.ts#L309-L347>
use super::schema;
use super::toml::{self, Loaded};
use crate::sources::{
    Discovery,
    json::{Document, pointer},
};
use serde_json::Value;
use std::collections::HashMap;

/// A syntactically valid `config.toml`.
pub(super) struct Config {
    pub file: usize,
    pub managed: bool,
    pub doc: Document,
    /// Sections ignored in full because of format errors, along with the error locations.
    pub broken: HashMap<String, Vec<String>>,
}

impl Config {
    /// The contents of a section, absent if the entire section was ignored.
    pub(super) fn valid(&self, section: &str) -> Option<&Value> {
        let value = self.doc.data.get(section)?;
        (!self.broken.contains_key(section)).then_some(value)
    }
}

/// All `config.toml` files used to determine the effective configuration.
#[derive(Default)]
pub(super) struct Configs {
    /// Layers in increasing order of precedence, with user configuration first and managed
    /// configuration last.
    pub layers: Vec<Config>,
    /// An unreadable file that could contain any setting.
    pub unread: Option<usize>,
}

impl Configs {
    /// Reads a registered file and adds it at the highest priority.
    pub(super) fn add(&mut self, scan: &mut Discovery<'_>, file: usize, managed: bool) {
        let doc = match toml::read(scan, file, &schema::CONFIG) {
            Loaded::Used(doc) => doc,
            Loaded::Rejected => return,
            Loaded::Unknown => {
                self.unread = Some(file);
                return;
            }
        };
        let broken = doc
            .data
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(name, value)| Some((name.clone(), schema::mismatch(name, value)?)))
            .collect();
        self.layers.push(Config {
            file,
            managed,
            doc,
            broken,
        });
    }

    /// The effective value and the configuration that supplies it. Excludes sections ignored in
    /// full.
    pub(super) fn effective(&self, path: &[&str]) -> Option<(&Config, &Value)> {
        self.layers.iter().rev().find_map(|config| {
            if config.broken.contains_key(path[0]) {
                return None;
            }
            Some((config, config.doc.data.pointer(&pointer(path))?))
        })
    }
}

impl Configs {
    /// Later fragments can complete or correct earlier files. Errors point to the file that
    /// supplies the final value of the field.
    pub(super) fn validate_managed(&mut self) {
        let start = self.layers.partition_point(|config| !config.managed);
        let layers = &mut self.layers[start..];
        if layers.len() < 2 {
            return;
        }
        let mut merged = Value::Null;
        for config in &mut *layers {
            overlay(&mut merged, &config.doc.data, &mut Vec::new());
            config.broken.clear();
        }
        for (section, value) in merged.as_object().into_iter().flatten() {
            let Some(mut wrong) = schema::mismatch(section, value) else {
                continue;
            };
            if let Some(source) = origin(layers, &mut wrong) {
                layers[source].broken.insert(section.clone(), wrong);
            }
        }
    }

    /// Only validation failures in sections with registered schemas prevent startup. Fields read
    /// directly by their consumers skip this step.
    /// <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/app/config/allSections.ts>
    pub(super) fn rejects(&self, file: usize) -> bool {
        let Some(layer) = self.layers.iter().find(|layer| layer.file == file) else {
            return true;
        };
        layer.broken.keys().any(|key| {
            !matches!(
                key.as_str(),
                "model_overrides"
                    | "cron"
                    | "default_model"
                    | "default_provider"
                    | "auto_session_title"
                    | "telemetry"
                    | "disable_feedback_survey"
            )
        })
    }
}

/// Merges objects field by field. Only arrays of hooks and full permission rules are concatenated
/// in order.
/// <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/app/managedPolicy/managedPolicyService.ts#L126-L144>
fn overlay<'a>(base: &mut Value, patch: &'a Value, path: &mut Vec<&'a str>) {
    match (base, patch) {
        (Value::Object(old), Value::Object(new)) => {
            for (key, value) in new {
                path.push(key);
                overlay(old.entry(key).or_insert(Value::Null), value, path);
                path.pop();
            }
        }
        (Value::Array(old), Value::Array(new))
            if matches!(path.as_slice(), ["hooks"] | ["permission", "rules"]) =>
        {
            old.extend(new.iter().cloned());
        }
        (base, patch) => *base = patch.clone(),
    }
}

/// Maps an error index in a concatenated array back to its index in the source file. For other
/// errors, finds the last declaration, or the enclosing table if a field is missing.
fn origin(layers: &[Config], wrong: &mut [String]) -> Option<usize> {
    let prefix = match wrong.first()?.as_str() {
        "hooks" => 1,
        "permission" if wrong.get(1).is_some_and(|k| k == "rules") => 2,
        _ => 0,
    };
    if prefix > 0
        && let Some(mut index) = wrong.get(prefix).and_then(|n| n.parse::<usize>().ok())
    {
        let path = pointer(&wrong[..prefix]);
        for (n, config) in layers.iter().enumerate() {
            if let Some(items) = config.doc.data.pointer(&path).and_then(Value::as_array) {
                if index < items.len() {
                    wrong[prefix] = index.to_string();
                    return Some(n);
                }
                index -= items.len();
            }
        }
    }
    for len in (1..=wrong.len()).rev() {
        let path = pointer(&wrong[..len]);
        if let Some(n) = layers
            .iter()
            .rposition(|config| config.doc.data.pointer(&path).is_some())
        {
            return Some(n);
        }
    }
    None
}
