//! `sources/parsed.rs` calls this parser for TOML files. It converts the `toml_edit` result to the
//! same tree (`Node`) as JSON so both formats share the logic for items, masking, and line numbers.
//! Tables become objects and arrays of tables become lists. Byte offsets refer to the original
//! text, using the key and value locations recorded by `toml_edit`.

use toml_edit::{Array, ArrayOfTables, Document, InlineTable, Item, Table, TomlError, Value};

use super::json::{Error, Json, Member, Node};
use crate::model::ParseErrorCode;

/// Parses TOML into a tree spanning the entire text. Syntax errors use the location reported by
/// `toml_edit` and always carry the `TomlSyntax` code. Since the parser's explanations are in
/// English only, the interface shows just the error location.
pub(crate) fn parse(text: &str) -> Result<Node, Error> {
    let document: Document<String> = text.parse().map_err(|e: TomlError| Error {
        at: e.span().map_or(0, |at| at.start),
        code: ParseErrorCode::TomlSyntax,
    })?;
    let mut root = table(document.as_table(), text);
    root.start = 0;
    root.end = text.len();
    Ok(root)
}

/// Converts a table to an object with one member per key and records each key's location. Skips
/// items without values.
fn table(table: &Table, text: &str) -> Node {
    let mut members = Vec::new();
    for (name, item) in table.iter() {
        // Use `get_key_value` to retrieve the key itself so we can locate it.
        if let (Some((key, _)), Some(value)) = (table.get_key_value(name), item_node(item, text)) {
            members.push(Member {
                name: name.to_owned(),
                // If an implicit table's key has no range of its own, use the position of its first
                // actual value.
                name_at: key.span().unwrap_or(value.start..value.start),
                value,
            });
        }
    }
    // A table's own range covers only its header. Its contents can extend further into the file.
    let own = table.span().unwrap_or_else(|| {
        // Intermediate tables created by dotted keys have no header. Start at the first explicit
        // member.
        let start = members
            .iter()
            .map(|m| m.name_at.start.min(m.value.start))
            .min()
            .unwrap_or(0);
        start..start
    });
    // Use the furthest end position among the header and all the values.
    let end = members
        .iter()
        .map(|m| m.value.end)
        .fold(own.end, usize::max);
    Node {
        string_span: None,
        path_id: String::new(),
        start: own.start,
        end,
        value: Json::Object(members),
    }
}

/// Converts a table item to a node for a value, a subtable, or an array of tables. The empty
/// placeholder `Item::None` has no node.
fn item_node(item: &Item, text: &str) -> Option<Node> {
    match item {
        Item::None => None,
        Item::Value(value) => Some(value_node(value, text)),
        Item::Table(t) => Some(table(t, text)),
        Item::ArrayOfTables(list) => Some(tables(list, text)),
    }
}

/// Converts an array of tables (one table per `[[name]]`) to a list that starts at the first table
/// and extends to the furthest table end.
fn tables(list: &ArrayOfTables, text: &str) -> Node {
    let items: Vec<Node> = list.iter().map(|t| table(t, text)).collect();
    let start = items.first().map_or(0, |n| n.start);
    let end = items.iter().map(|n| n.end).max().unwrap_or(start);
    Node {
        string_span: None,
        path_id: String::new(),
        start,
        end,
        value: Json::Array(items),
    }
}

/// Converts a value to a node spanning its source range. Preserves number notation as in JSON,
/// treats dates and times as strings, and recursively converts arrays and inline tables.
fn value_node(value: &Value, text: &str) -> Node {
    let span = value.span().unwrap_or(0..0);
    // Get the value exactly as written in the file.
    let written = text.get(span.clone()).unwrap_or("");
    let (start, end) = (span.start, span.end);
    let json = match value {
        Value::String(s) => {
            // The node spans the entire value as written. Only the string content range excludes
            // the surrounding quotes or triple quotes.
            let triple = written.starts_with("\"\"\"") || written.starts_with("'''");
            let quotes = if triple { 3 } else { 1 };
            return Node {
                start,
                end,
                string_span: Some(start + quotes..end - quotes),
                path_id: String::new(),
                // `s.value()` holds the parsed contents with escapes already decoded.
                value: Json::String(s.value().clone()),
            };
        }
        Value::Integer(_) | Value::Float(_) => Json::Number(written.to_owned()),
        Value::Boolean(b) => Json::Bool(*b.value()),
        Value::Datetime(d) => Json::String(d.value().to_string()),
        Value::Array(list) => Json::Array(array(list, text)),
        Value::InlineTable(t) => Json::Object(inline(t, text)),
    };
    Node {
        string_span: matches!(json, Json::String(_)).then_some(start..end),
        path_id: String::new(),
        start,
        end,
        value: json,
    }
}

/// Converts each value in the array to a node.
fn array(list: &Array, text: &str) -> Vec<Node> {
    list.iter().map(|v| value_node(v, text)).collect()
}

/// Converts each key in an inline table such as `{ a = 1 }` to a member and records the key's
/// position.
fn inline(table: &InlineTable, text: &str) -> Vec<Member> {
    table
        .iter()
        .filter_map(|(name, value)| {
            let (key, _) = table.get_key_value(name)?;
            Some(Member {
                name: name.to_owned(),
                name_at: key.span().unwrap_or(0..0),
                value: value_node(value, text),
            })
        })
        .collect()
}

#[cfg(test)]
#[path = "../../tests/unit/format/toml.rs"]
mod tests;
