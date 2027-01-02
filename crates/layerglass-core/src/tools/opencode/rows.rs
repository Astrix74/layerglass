//! Expands objects level by level using the catalog. Preserves the names users wrote and each
//! item's position in the source text.
use super::{
    schema::{Check, Mode, RULES},
    texts::TEXTS,
};
use crate::format::shape::Shape;
use crate::model::declaration::{Category, Reason::*, State::*};
use crate::sources::{Fact, json::Document};
use serde_json::Value;

/// A setting awaiting comparison with other sources.
pub(super) struct Row<'a> {
    pub name: String,
    pub id: &'a str,
    pub value: &'a Value,
    pub mode: Mode,
    pub fact: Fact,
}

/// Items expanded from one main configuration file. Standalone extensions follow their own loading
/// rules.
pub(super) fn collect(doc: &Document, legacy: bool) -> Vec<Row<'_>> {
    let mut rows = Vec::new();
    for (key, value) in doc.data.as_object().into_iter().flatten() {
        if key != "$schema" {
            walk(doc, &mut rows, &[key], value, legacy);
        }
    }
    rows
}

/// Lists only the next level of expandable objects. For named entries, the name is the last segment
/// of the path.
fn walk<'a>(
    doc: &Document,
    rows: &mut Vec<Row<'a>>,
    path: &[&'a str],
    value: &'a Value,
    legacy: bool,
) {
    if rows.len() > crate::sources::ENTRY_LIMIT {
        return;
    }
    let table = TEXTS.settings[0].1;
    let name = path.join(".");
    let id = path[path.len() - 1];
    let container = table.has_keys_under(path);
    if path == ["mcp", "timeout"]
        && value
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(|s| matches!(s, "local" | "remote"))
    {
        return;
    }
    if container && let Some(items) = value.as_object().filter(|o| !o.is_empty()) {
        let missing = match path {
            ["mcp", "timeout"] => !items
                .keys()
                .any(|key| matches!(key.as_str(), "startup" | "catalog" | "execution")),
            ["worktree"] => !items.contains_key("directory"),
            ["websearch"] => !items.contains_key("provider"),
            _ => false,
        };
        if missing {
            let fact = Fact::new(
                Category::Settings,
                &name,
                Invalid,
                InvalidDeclaration,
                doc.at(path),
            );
            rows.push(Row {
                name: name.clone(),
                id,
                value,
                mode: Mode::Unknown,
                fact,
            });
        }
        for (key, item) in items {
            let mut next = path.to_vec();
            next.push(key);
            walk(doc, rows, &next, item, legacy);
        }
        return;
    }
    let empty = value.as_object().is_some_and(|o| o.is_empty());
    let pattern = table
        .find(path)
        .map(|key| key.written.as_str())
        .unwrap_or(&name);
    let rule = RULES
        .iter()
        .find(|(k, _, _)| *k == pattern && k.split('.').count() == path.len());
    let (check, mode) = match (path, empty, rule) {
        (
            ["mcp"] | ["mcp", "servers"] | ["agents" | "agent" | "mode" | "command" | "commands"],
            false,
            _,
        ) if !legacy || path[0] == "mcp" => return,
        (["mcp", "timeout"], true, _) => (Check::Value(Shape::Any), Mode::Unknown),
        (["experimental"], true, _) => (Check::Value(Shape::Any), Mode::Flag),
        (["tool_output" | "warming"], true, _) => (Check::Value(Shape::Any), Mode::Field),
        (["experimental", "image_generate" | "video_generate"], true, _) => {
            (Check::Value(Shape::Any), Mode::Field)
        }
        (["formatter"], true, _) => (Check::Value(Shape::Any), Mode::EmptyFormatter),
        (["worktree" | "websearch"], true, _) => (Check::Value(Shape::Text), Mode::Field),
        (_, true, _) if container => (Check::Value(Shape::Any), Mode::Unknown),
        (_, _, Some((_, check, mode))) => (*check, *mode),
        (_, _, None) if container => (Check::Value(Shape::Map(&Shape::Any)), Mode::Field),
        _ => (Check::Value(Shape::Any), Mode::Unknown),
    };
    let category = match mode {
        _ if matches!(path, ["provider" | "providers"]) => Category::Providers,
        _ if matches!(path, ["command" | "commands"]) => Category::Commands,
        _ if matches!(path, ["agent" | "agents" | "mode"]) => Category::Agents,
        _ if matches!(path, ["mcp"] | ["mcp", "servers"]) => Category::Mcp,
        _ if matches!(path, ["skills"]) => Category::Skills,
        Mode::Provider => Category::Providers,
        Mode::Extension(kind) => kind,
        Mode::Plugin => Category::Plugins,
        _ => Category::Settings,
    };
    let label = match mode {
        Mode::Extension(Category::Agents | Category::Commands) => id,
        _ => &name,
    };
    let mut fact = Fact::new(category, label, Selected, DeclaredHere, doc.at(path));
    if pattern != name {
        fact.documented = Some(pattern.split('.').map(str::to_owned).collect());
    }
    match mode {
        Mode::Extension(kind) => {
            let listed_elsewhere = !legacy
                || matches!(
                    kind,
                    Category::Mcp | Category::Instructions | Category::Skills
                );
            if listed_elsewhere && !value.as_array().is_some_and(|a| a.is_empty()) {
                return;
            }
            fact.set(Declared, LoadingNotChecked, None);
        }
        Mode::Plugin => {
            if let Some(items) = value.as_array().filter(|a| !a.is_empty()) {
                for (i, item) in items.iter().enumerate() {
                    if rows.len() > crate::sources::ENTRY_LIMIT {
                        break;
                    }
                    let package = item
                        .as_str()
                        .or_else(|| item.get("package")?.as_str())
                        .or_else(|| item.get(0)?.as_str())
                        .unwrap_or(id);
                    let mut fact = Fact::new(
                        category,
                        package,
                        Declared,
                        LoadingNotChecked,
                        doc.at(&[id, &i.to_string()]),
                    );
                    if !legacy && !check.accepts(item) {
                        fact.set(Invalid, InvalidDeclaration, None);
                    }
                    rows.push(Row {
                        name: name.clone(),
                        id,
                        value: item,
                        mode,
                        fact,
                    });
                }
                return;
            }
            if value.is_array() {
                fact.set(Declared, LoadingNotChecked, None);
            } else {
                fact.set(Invalid, InvalidDeclaration, None);
            }
        }
        _ if legacy => fact.set(Declared, LoadingNotChecked, None),
        _ if matches!(check, Check::Items(_)) && value.is_array() => {
            let mut good = false;
            let mut runtime = false;
            for (i, item) in value.as_array().into_iter().flatten().enumerate() {
                if rows.len() > crate::sources::ENTRY_LIMIT {
                    break;
                }
                if check.accepts(item) {
                    good = true;
                    continue;
                }
                let mut parts = path.to_vec();
                let index = i.to_string();
                parts.push(&index);
                let mut error = Fact::new(
                    category,
                    &format!("{name}.{i}"),
                    Invalid,
                    InvalidDeclaration,
                    doc.at(&parts),
                );
                if variable(item) {
                    error.set(Unconfirmed, RuntimeRequired, None);
                    runtime = true;
                }
                rows.push(Row {
                    name: name.clone(),
                    id,
                    value: item,
                    mode: Mode::Unknown,
                    fact: error,
                });
            }
            if !good && value.as_array().is_some_and(|a| !a.is_empty()) {
                if runtime {
                    fact.set(Unconfirmed, RuntimeRequired, None);
                } else {
                    fact.set(Invalid, InvalidDeclaration, None);
                }
            }
        }
        Mode::Reference
            if id.is_empty()
                || id.contains(['/', ',', '`'])
                || id.contains(char::is_whitespace) =>
        {
            fact.set(Invalid, InvalidDeclaration, None)
        }
        _ if matches!(check, Check::Items(_)) || !check.accepts(value) => {
            if !matches!(mode, Mode::Update) && variable(value) {
                fact.set(Unconfirmed, RuntimeRequired, None);
            } else {
                fact.set(Invalid, InvalidDeclaration, None);
            }
        }
        Mode::Ignored | Mode::InactiveFlag => fact.set(Disabled, NotRead, None),
        Mode::Unknown => fact.set(Declared, LoadingNotChecked, None),
        _ => {}
    }
    rows.push(Row {
        name,
        id,
        value,
        mode,
        fact,
    });
}

/// Recognizes only markers that OpenCode replaces at runtime. Reads neither variables nor
/// referenced files.
fn variable(value: &Value) -> bool {
    match value {
        Value::String(text) => ["{env:", "{file:"].iter().any(|token| {
            text.split_once(token)
                .is_some_and(|(_, tail)| tail.find('}').is_some_and(|i| i > 0))
        }),
        Value::Array(items) => items.iter().any(variable),
        Value::Object(items) => items.values().any(variable),
        _ => false,
    }
}
