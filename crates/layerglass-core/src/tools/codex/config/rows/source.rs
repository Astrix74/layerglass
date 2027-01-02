//! Maps effective configuration to original rows. Documented aliases follow the same rules, and
//! detail links still open the row as written in the original file. Ordinary files and managed
//! requirements each follow their own row rules in `rows` so merged sources never produce IDs for
//! nonexistent rows.

use super::super::merge::keys::{RENAMED, toggle};
use crate::format::json::Json;
use crate::model::ConfigDomain;
use crate::reading::JsonFile;

/// Finds the original configuration row from a canonical key path. For tables of named items and
/// tables without separate rows for each key, returns the row containing the field.
pub(in crate::tools::codex::config) fn item_id(
    read: &JsonFile,
    names: &[&str],
    domain: ConfigDomain,
) -> Option<String> {
    let mut names = names.to_vec();
    if domain == ConfigDomain::Requirements
        && names.first() == Some(&"features")
        && read.node.get("features").is_none()
        && read.node.get("feature_requirements").is_some()
    {
        names[0] = "feature_requirements";
    }
    for (table, old, new) in RENAMED {
        let table = if names[0] == "feature_requirements" && table == "features" {
            names[0]
        } else {
            table
        };
        if names[0] == table
            && names[1..].starts_with(new)
            && let Some(written) = read.node.get(table)
            && written.get(old).is_some()
            && let Some((last, parents)) = new.split_last()
            && parents
                .iter()
                .try_fold(written, |node, name| node.get(name))
                .is_none_or(|node| node.members().is_some() && node.get(last).is_none())
        {
            names.splice(1..=new.len(), [old]);
        }
    }
    // A boolean feature is the switch entry in the merged table. The original file has only the
    // feature row.
    if let [table, feature, last] = names[..]
        && toggle(&names[..2]) == Some(last)
        && let Some(written) = read.node.get(table).and_then(|table| table.get(feature))
        && matches!(written.value, Json::Bool(_))
    {
        names.truncate(2);
    }
    names
        .iter()
        .try_fold(read.node, |node, name| node.get(name))?;
    let row = super::rows(read.node, domain)
        .into_iter()
        .find(|row| names.starts_with(&row.names()))?;
    Some(super::key_item_id(read.key, &row.names()))
}

/// Returns the original configuration row for a top-level key. If the key spans several rows,
/// returns the first.
pub(in crate::tools::codex::config) fn top_item_id(
    read: &JsonFile,
    key: &str,
    domain: ConfigDomain,
) -> Option<String> {
    let row = super::rows(read.node, domain)
        .into_iter()
        .find(|row| row.top().name == key)?;
    Some(super::key_item_id(read.key, &row.names()))
}
