//! Reads Kimi Code TOML files. Normalizes keys to the documented snake_case spelling and keeps the
//! original spelling for source locations. Kimi converts snake_case keys to camelCase when reading,
//! so camelCase also works directly in the file.
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/app/config/toml.ts>
use crate::format::{
    json::{Json, LineIndex, Node, Step},
    shape::{Others, Shape},
    toml,
};
use crate::model::{
    ReferenceProblem,
    declaration::{Category, Reason, State},
};
use crate::sources::{At, Discovery, Fact, json::Document};
use serde_json::Value;

/// The result of reading a TOML file.
pub(super) enum Loaded {
    Used(Document),
    /// A syntax error or broken link rules out any usable content.
    Rejected,
    /// The file is unreadable and its contents are unknown.
    Unknown,
}

/// Reads a registered file and normalizes key names according to `shape`. Reports syntax errors on
/// the lines where they occur.
pub(super) fn read(scan: &mut Discovery<'_>, file: usize, shape: &Shape) -> Loaded {
    if let Some(problem) = scan.catalog.files[file].problem {
        scan.incomplete_source(file);
        return match problem {
            ReferenceProblem::BrokenLink => Loaded::Rejected,
            _ => Loaded::Unknown,
        };
    }
    let Some(raw) = scan.source(file) else {
        scan.incomplete_source(file);
        return Loaded::Unknown;
    };
    match toml::parse(raw) {
        Ok(root) => Loaded::Used(Document {
            data: value(&root, Some(shape)),
            root,
        }),
        Err(error) => {
            let fact = Fact::new(
                Category::Settings,
                Category::Settings.key(),
                State::Invalid,
                Reason::InvalidDeclaration,
                At::Line(LineIndex::new(raw).line(error.at)),
            );
            scan.catalog.incomplete = true;
            scan.record(file, fact);
            Loaded::Rejected
        }
    }
}

/// The field table for each list entry.
fn element(shape: Option<&Shape>) -> Option<&Shape> {
    match shape {
        Some(Shape::List(item, _)) => Some(*item),
        _ => None,
    }
}

/// Converts key names for the rules according to the field table without changing the original
/// tree.
fn value(node: &Node, shape: Option<&Shape>) -> Value {
    match &node.value {
        Json::Object(members) => Value::Object(
            members
                .iter()
                .map(|member| {
                    let (name, inner) = field(&member.name, shape);
                    (name, value(&member.value, inner))
                })
                .collect(),
        ),
        Json::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| value(item, element(shape)))
                .collect(),
        ),
        Json::Number(written) => number(written),
        Json::String(text) => Value::String(text.clone()),
        Json::Bool(on) => Value::Bool(*on),
        Json::Null => Value::Null,
    }
}

/// Compares names using the config.toml field table, selects the last occurrence of the key and
/// preserves its original spelling.
pub(super) fn at(doc: &Document, names: &[impl AsRef<str>]) -> At {
    let mut shape = Some(&super::schema::CONFIG);
    let mut node = &doc.root;
    let mut path = Vec::with_capacity(names.len());
    for name in names {
        let name = name.as_ref();
        match &node.value {
            Json::Object(members) => {
                let Some((member, inner)) = members.iter().rev().find_map(|member| {
                    let (key, inner) = field(&member.name, shape);
                    (key == name).then_some((member, inner))
                }) else {
                    return At::File;
                };
                path.push(Step::Name(member.name.clone()));
                node = &member.value;
                shape = inner;
            }
            Json::Array(items) => {
                let Some(n) = name.parse::<usize>().ok().filter(|&n| n < items.len()) else {
                    return At::File;
                };
                path.push(Step::Place(n));
                node = &items[n];
                shape = element(shape);
            }
            _ => return At::File,
        }
    }
    At::Path(path)
}

/// A key's name and value shape in the field table. Converts camelCase to snake_case only when the
/// corresponding snake_case field exists. Leaves other names unchanged.
fn field<'a>(name: &str, shape: Option<&'a Shape>) -> (String, Option<&'a Shape>) {
    match shape {
        Some(Shape::Object(fields, others)) => {
            let known = |name: &str| fields.iter().find(|field| field.name == name);
            let snake = snake(name);
            if let Some(field) = known(name).or_else(|| known(&snake)) {
                return (field.name.to_owned(), Some(&field.shape));
            }
            let inner = match others {
                Others::Shaped(shape) => Some(*shape),
                _ => None,
            };
            (name.to_owned(), inner)
        }
        Some(Shape::Map(item)) => (name.to_owned(), Some(item)),
        _ => (name.to_owned(), None),
    }
}

/// Converts `defaultModel` to `default_model`.
fn snake(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            out.push('_');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

/// TOML accepts numeric forms that JSON lacks, including underscores, leading plus signs and
/// hexadecimal, octal and binary notation. Infinity and NaN have no JSON number equivalents, so
/// they become null and fail format validation.
fn number(written: &str) -> Value {
    let text = written.replace('_', "");
    for (prefix, radix) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        if let Some(digits) = text.strip_prefix(prefix) {
            return i64::from_str_radix(digits, radix).map_or(Value::Null, Value::from);
        }
    }
    let text = text.strip_prefix('+').unwrap_or(&text);
    match text.parse::<i64>() {
        Ok(whole) => Value::from(whole),
        Err(_) => text.parse::<f64>().map_or(Value::Null, Value::from),
    }
}
