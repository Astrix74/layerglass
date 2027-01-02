//! Checks that items cover every key in a configuration, using the same method for all tools.
#![allow(dead_code)] // Each test binary compiles its own copy and uses only part of it.

use layerglass_core::{
    Scan,
    model::{Detail, Item, Lines, TokenKind, ToolId, declaration::Content},
};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

/// A key missing from the catalog must still appear if the configuration specifies it.
const UNKNOWN: &str = "madeUp";

/// Returns the keys in catalog `table` plus one unknown key. Replaces placeholders such as `<name>`
/// with `sample`. Skips separate entries for keys with children and omits fields inside lists (`[]`
/// and `<index>`).
pub fn documented_keys(table: &str) -> Vec<Vec<String>> {
    let mut keys: Vec<Vec<String>> = table_keys(table).iter().map(|key| sample(key)).collect();
    keys.push(vec![UNKNOWN.to_owned()]);
    keys.sort();
    keys.dedup();
    let all = keys.clone();
    keys.retain(|key| {
        !all.iter()
            .any(|other| other.len() > key.len() && other.starts_with(key))
    });
    keys
}

/// Keys as written in the catalog, excluding fields inside lists.
fn table_keys(table: &str) -> Vec<String> {
    let table: Value = serde_json::from_str(table).unwrap();
    let rows = table["keys"].as_array().unwrap();
    rows.iter()
        .map(|row| row["key"].as_str().unwrap().to_owned())
        .filter(|key| !key.contains("[]") && !key.contains("<index>"))
        .collect()
}

/// Converts a key such as `providers.<name>` into a key suitable for a configuration file.
fn sample(key: &str) -> Vec<String> {
    key.split('.')
        .map(|name| match name.starts_with('<') {
            true => "sample".to_owned(),
            false => name.to_owned(),
        })
        .collect()
}

/// Writes JSON with one key per line and string values throughout. Even keys with the wrong value
/// type must appear.
pub fn as_json(keys: &[Vec<String>]) -> String {
    let mut root = Map::new();
    for key in keys {
        let (last, above) = key.split_last().unwrap();
        let mut at = &mut root;
        for name in above {
            at = at
                .entry(name)
                .or_insert_with(|| json!({}))
                .as_object_mut()
                .unwrap();
        }
        at.insert(last.clone(), json!("x"));
    }
    serde_json::to_string_pretty(&root).unwrap()
}

/// Writes TOML with one key per line.
pub fn as_toml(keys: &[Vec<String>]) -> String {
    keys.iter()
        .map(|key| {
            let names: Vec<_> = key.iter().map(|name| format!("\"{name}\"")).collect();
            format!("{} = \"x\"\n", names.join("."))
        })
        .collect()
}

/// Returns keys in `path` that no item covers, formatted as "line number: line text". Uses `path`
/// as shown in the report. A key counts as covered if its line falls within an item's line range,
/// so each key needs its own line and each list stays on one line. Checks the keys inside objects
/// and TOML tables, skipping lines that only open an object or name a table.
pub fn unlisted_keys(scan: &Scan, tool: ToolId, path: &str) -> Vec<String> {
    uncovered(scan, tool, path, |at, line| {
        (at.from..=at.to).contains(&line)
    })
}

/// Returns keys without their own item in the same format as [`unlisted_keys`]. An item must start
/// at the key itself. A parent item doesn't count. Each user-named entry occupies one line, with no
/// separate items for its fields.
pub fn keys_without_entry(scan: &Scan, tool: ToolId, path: &str) -> Vec<String> {
    uncovered(scan, tool, path, |at, line| at.from == line)
}

/// Returns keys from catalog `table` that appear in `path` but whose descriptions no item can find.
/// The file at `path` must be built from [`documented_keys`]. A mismatched name or incorrectly
/// registered location leaves the row without a description or a topic.
pub fn keys_without_text(scan: &Scan, tool: ToolId, path: &str, table: &str) -> Vec<String> {
    let found: BTreeSet<&str> = items(scan, tool, path)
        .into_iter()
        .filter_map(|item| match &item.detail {
            Detail::Declaration(row) => match &row.content {
                Some(Content::Setting(setting)) => setting.doc_key.as_deref(),
                _ => None,
            },
            _ => None,
        })
        .collect();
    let written = documented_keys(table);
    table_keys(table)
        .into_iter()
        .filter(|key| written.contains(&sample(key)) && !found.contains(key.as_str()))
        .collect()
}

/// All items in `path` from both the personal and project pages.
fn items<'a>(scan: &'a Scan, tool: ToolId, path: &str) -> Vec<&'a Item> {
    let report = scan.report();
    let file = report
        .files
        .iter()
        .find(|file| file.path == path)
        .unwrap_or_else(|| panic!("failed to read {path}"));
    let setups = &report.tools.iter().find(|t| t.id == tool).unwrap().setups;
    setups
        .iter()
        .flat_map(|setup| {
            let projects = setup.projects.iter().flat_map(|project| &project.kinds);
            setup.kinds.iter().chain(projects)
        })
        .flat_map(|kind| &kind.items)
        .filter(|item| item.file == file.id)
        .collect()
}

/// Checks each key for an item that satisfies `covers`.
fn uncovered(
    scan: &Scan,
    tool: ToolId,
    path: &str,
    covers: impl Fn(&Lines, u32) -> bool,
) -> Vec<String> {
    let report = scan.report();
    let file = report
        .files
        .iter()
        .find(|file| file.path == path)
        .unwrap_or_else(|| panic!("failed to read {path}"));
    assert_eq!(file.error, None, "{path}");
    let listed: Vec<_> = items(scan, tool, path)
        .into_iter()
        .filter_map(|item| item.lines)
        .collect();
    let view = scan.read_file_for_tool(&file.id, Some(tool)).unwrap();
    let mut written: Vec<u32> = view
        .tokens
        .iter()
        .filter(|token| token.kind == TokenKind::Key)
        .map(|token| token.line)
        .collect();
    written.dedup();
    assert!(!written.is_empty(), "no keys in {path}");
    written
        .into_iter()
        .filter(|&line| !listed.iter().any(|at| covers(at, line)))
        .map(|line| {
            (
                line,
                view.text.lines().nth(line as usize - 1).unwrap().trim(),
            )
        })
        .filter(|(_, text)| !text.ends_with('{') && !text.starts_with('['))
        .map(|(line, text)| format!("{line}: {text}"))
        .collect()
}
