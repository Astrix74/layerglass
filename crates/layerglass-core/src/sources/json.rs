//! Extracts rule values and declaration locations from a JSON tree with source positions.
use super::At;
use crate::{
    format::json::{self, Json, Node, Step},
    model::{Lang, declaration::Reason},
};
use serde_json::Value;

/// The values used by the rules and the original source tree. Both are retained only during rule
/// evaluation.
pub(crate) struct Document {
    pub data: Value,
    pub root: Node,
}

impl Document {
    /// Looks up names one level at a time as written in the file. A number is an index only within
    /// a list.
    pub(crate) fn at(&self, names: &[impl AsRef<str>]) -> At {
        let mut path = Vec::with_capacity(names.len());
        let mut node = &self.root;
        for name in names {
            let name = name.as_ref();
            match &node.value {
                Json::Array(items) => {
                    let Some(n) = name.parse::<usize>().ok().filter(|&n| n < items.len()) else {
                        return At::File;
                    };
                    path.push(Step::Place(n));
                    node = &items[n];
                }
                _ => {
                    let Some(child) = node.get(name) else {
                        return At::File;
                    };
                    path.push(Step::Name(name.to_owned()));
                    node = child;
                }
            }
        }
        At::Path(path)
    }

    /// Uses the same JSON Pointer to locate the source when a rule already uses it to retrieve the
    /// value.
    pub(crate) fn at_pointer(&self, pointer: &str) -> At {
        let names: Vec<_> = pointer
            .split('/')
            .skip(1)
            .map(|part| part.replace("~1", "/").replace("~0", "~"))
            .collect();
        self.at(&names)
    }
}

/// Builds a JSON Pointer from successive key names so rules can extract fields from configuration
/// values.
pub(crate) fn pointer(path: &[impl AsRef<str>]) -> String {
    path.iter()
        .map(|key| format!("/{}", key.as_ref().replace('~', "~0").replace('/', "~1")))
        .collect()
}

/// Configuration rules use only registered content read within scope. A parse failure can't
/// establish an override. The returned reason distinguishes malformed files from parser limits.
pub(super) fn settings(lang: Lang, raw: &str) -> Result<Document, Reason> {
    let root = json::parse_as(lang, raw).map_err(|error| {
        if error.code.is_limit() {
            Reason::IncompleteSource
        } else {
            Reason::Malformed
        }
    })?;
    Ok(Document {
        data: into_value(&root),
        root,
    })
}

/// Collects object members in source order. The last value for a duplicate key wins.
pub(crate) fn into_value(node: &Node) -> Value {
    match &node.value {
        Json::Null => Value::Null,
        Json::Bool(v) => Value::Bool(*v),
        Json::String(v) => Value::String(v.clone()),
        Json::Number(v) => number(v),
        Json::Array(items) => Value::Array(items.iter().map(into_value).collect()),
        Json::Object(items) => Value::Object(
            items
                .iter()
                .map(|m| (m.name.clone(), into_value(&m.value)))
                .collect(),
        ),
    }
}

/// Preserves integer precision where possible. Rules treat nonfinite numbers that JSON can't
/// represent as null.
fn number(raw: &str) -> Value {
    let unsigned = raw.trim_start_matches(['+', '-']);
    if let Some(hex) = unsigned
        .strip_prefix("0x")
        .or_else(|| unsigned.strip_prefix("0X"))
    {
        let negative = raw.starts_with('-');
        if let Ok(n) = u64::from_str_radix(hex, 16) {
            if !negative {
                return Value::from(n);
            }
            if let Ok(n) = i64::try_from(-i128::from(n)) {
                return Value::from(n);
            }
        }
        let n = hex.chars().fold(0.0, |sum, c| {
            sum * 16.0 + f64::from(c.to_digit(16).unwrap_or(0))
        });
        return Value::from(if negative { -n } else { n });
    }
    if let Ok(n) = raw.parse::<u64>() {
        Value::from(n)
    } else if let Ok(n) = raw.parse::<i64>() {
        Value::from(n)
    } else {
        Value::from(raw.parse::<f64>().unwrap_or(f64::NAN))
    }
}

#[cfg(test)]
#[path = "../../tests/unit/sources/json.rs"]
mod tests;
