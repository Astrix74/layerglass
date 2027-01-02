//! Selects decoding rules by the named extension's source. Invalid declarations don't compete with
//! others of the same name. See
//! <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/schema/src/config/agent.ts> and
//! <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/v1/config/agent.ts>, along
//! with command.ts in each respective directory.
use super::values::{EFFECT, OBJECT, PAIRS, PERMISSION, model, object};
use crate::format::shape::{
    Shape::{self, *},
    field, fits,
};
use crate::model::declaration::Category;
use serde_json::Value;

/// The Markdown body overrides the corresponding field. Reads subagents in the legacy format if
/// they use legacy fields and no fields exclusive to the new format.
/// <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/plugin/agent.ts#L156-L176>
pub(super) fn markdown(kind: Category, fields: &mut Value) -> &'static str {
    let Some(fields) = fields.as_object_mut() else {
        return "";
    };
    let (key, body) = match kind {
        Category::Commands => ("commands", "template"),
        Category::Agents => {
            let shared = [
                "name",
                "variant",
                "model",
                "description",
                "mode",
                "hidden",
                "color",
                "steps",
            ];
            let native = ["permissions", "request", "system", "disabled"];
            if fields.keys().any(|k| !shared.contains(&k.as_str()))
                && !native.iter().any(|k| fields.contains_key(*k))
            {
                ("agent", "prompt")
            } else {
                ("agents", "system")
            }
        }
        _ => return "skills",
    };
    fields.insert(body.into(), Value::String(String::new()));
    key
}

/// The new format ignores unsupported colors. The legacy format requires a string for the model and
/// drops references it can't convert during migration.
pub(super) fn valid(kind: Category, key: &str, node: &Value) -> bool {
    let accepts = |key: &str, shape: Shape| {
        node.get(key)
            .is_none_or(|v| fits(v, &shape, &mut Vec::new()))
    };
    if !node.is_object() || !accepts("description", Text) {
        return false;
    }
    if kind == Category::Skills {
        return accepts("name", Text);
    }
    let old = matches!(key, "agent" | "mode" | "command");
    if old {
        if !accepts("model", Text) || !accepts("variant", Text) {
            return false;
        }
    } else if !node.get("model").is_none_or(model) {
        return false;
    }
    if kind == Category::Commands {
        return node.get("template").is_some_and(Value::is_string)
            && accepts("agent", Text)
            && accepts("subtask", Switch)
            && (old || accepts("subagent", Switch));
    }
    const REQUEST: Shape = object(&[field("headers", PAIRS), field("body", OBJECT)]);
    accepts("mode", Word(&["subagent", "primary", "all"]))
        && accepts("hidden", Switch)
        && accepts("steps", PositiveWhole)
        && if old {
            accepts("disable", Switch)
                && accepts("prompt", Text)
                && accepts("tools", Map(&Switch))
                && accepts("options", OBJECT)
                && accepts("maxSteps", PositiveWhole)
                && accepts("temperature", Between(f64::MIN, f64::MAX))
                && accepts("top_p", Between(f64::MIN, f64::MAX))
                && node.get("color").is_none_or(color)
                && node.get("permission").is_none_or(permission)
        } else {
            accepts("disabled", Switch)
                && accepts("system", Text)
                && accepts("permissions", List(&PERMISSION, 0))
                && accepts("request", REQUEST)
        }
}

/// The legacy format accepts only theme color names and six-digit hexadecimal colors.
fn color(value: &Value) -> bool {
    match value.as_str() {
        Some("primary" | "secondary" | "accent" | "success" | "warning" | "error" | "info") => true,
        Some(text) => text
            .strip_prefix('#')
            .is_some_and(|s| s.len() == 6 && s.bytes().all(|c| c.is_ascii_hexdigit())),
        None => false,
    }
}

/// Three legacy permissions accept only actions and can't specify rules by resource.
/// <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/v1/config/permission.ts>
fn permission(value: &Value) -> bool {
    let action = |v: &Value| fits(v, &EFFECT, &mut Vec::new());
    action(value)
        || value.as_object().is_some_and(|rules| {
            rules.iter().all(|(key, v)| {
                action(v)
                    || !matches!(key.as_str(), "question" | "websearch" | "doom_loop")
                        && fits(v, &Map(&EFFECT), &mut Vec::new())
            })
        })
}
