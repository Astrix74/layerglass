//! The marketplace installation record `installed_plugins.json` lists each plugin's ID and
//! installation directory.
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/plugins/marketplace.ts>
use super::Source;
use crate::fs::paths;
use crate::sources::{At, json::Document};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// A plugin in the installation records.
pub(super) struct Record {
    pub(super) at: At,
    pub(super) source: Source,
    /// The name, shown only if the plugin can't be found or the manifest is a duplicate.
    pub(super) name: String,
    pub(super) marketplace: String,
    pub(super) folder: PathBuf,
}

/// A malformed record that ZCode skips. For list entries, `name` falls back to the ID and then to
/// `plugins`. For keyed entries, it holds the key.
pub(super) struct Faulty {
    pub(super) at: At,
    pub(super) name: String,
}

/// Returns all plugins in the installation records. Accepts a list or an object keyed by plugin ID.
pub(super) fn records(doc: &Document, storage: &Path) -> Vec<Result<Record, Faulty>> {
    match doc.data.get("plugins") {
        Some(Value::Array(entries)) => {
            let read = |(n, entry): (usize, &Value)| {
                let at = doc.at(&["plugins", &n.to_string()]);
                listed(entry, storage, at.clone()).ok_or_else(|| Faulty {
                    at,
                    name: ["name", "id"]
                        .iter()
                        .find_map(|key| text(entry, key))
                        .unwrap_or("plugins")
                        .to_owned(),
                })
            };
            entries.iter().enumerate().map(read).collect()
        }
        Some(Value::Object(entries)) => entries
            .iter()
            .flat_map(|(id, entry)| {
                let copies = entry
                    .as_array()
                    .map_or(std::slice::from_ref(entry), Vec::as_slice);
                copies.iter().enumerate().map(move |(n, copy)| {
                    let at = if entry.is_array() {
                        doc.at(&["plugins", id, &n.to_string()])
                    } else {
                        doc.at(&["plugins", id])
                    };
                    let name = id.clone();
                    keyed(id, copy, at.clone()).ok_or(Faulty { at, name })
                })
            })
            .collect(),
        Some(_) => vec![Err(Faulty {
            at: doc.at(&["plugins"]),
            name: "plugins".to_owned(),
        })],
        None => vec![],
    }
}

/// Reads a list entry. All fields are required, including `installPath`. An empty path selects the
/// cache directory derived from the marketplace, plugin name and version.
fn listed(entry: &Value, storage: &Path, at: At) -> Option<Record> {
    text(entry, "id").and(text(entry, "installedAt"))?;
    text(entry, "scope").filter(|scope| ["user", "workspace"].contains(scope))?;
    let (name, marketplace) = (text(entry, "name")?, text(entry, "marketplace")?);
    let (version, path) = (text(entry, "version")?, text(entry, "installPath")?);
    let folder = if path.is_empty() {
        let parts = [marketplace, name, version].map(stored);
        let own: PathBuf = parts.iter().collect();
        storage.join("cache").join(own)
    } else {
        paths::normalize(Path::new(path))
    };
    Some(Record {
        at,
        source: Source::Installed,
        name: name.to_owned(),
        marketplace: marketplace.to_owned(),
        folder,
    })
}

/// An object entry keyed by `name@marketplace`.
fn keyed(id: &str, entry: &Value, at: At) -> Option<Record> {
    let (name, marketplace) = id.rsplit_once('@')?;
    let path = text(entry, "installPath").filter(|path| !path.is_empty())?;
    (!name.is_empty() && !marketplace.is_empty()).then(|| Record {
        at,
        source: Source::Installed,
        name: name.to_owned(),
        marketplace: marketplace.to_owned(),
        folder: paths::normalize(Path::new(path)),
    })
}

/// A string field in the record.
fn text<'a>(entry: &'a Value, key: &str) -> Option<&'a str> {
    entry.get(key).and_then(Value::as_str)
}

/// Replaces all but ASCII letters, digits and `_.@-` with hyphens in cache directory names.
fn stored(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "_.@-".contains(c) {
                c
            } else {
                '-'
            }
        })
        .collect()
}
