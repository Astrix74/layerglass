//! Finds and validates the plugin manifest. ZCode checks `.zcode-plugin`, `.claude-plugin`, and
//! `.codex-plugin` under the plugin directory in order. It uses only the first manifest it finds,
//! even if invalid. Manifest paths are relative to the plugin directory and must stay inside it.
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/plugins/discovery/index.ts>
use crate::format::shape::{Others, Shape, field, fits};
use crate::fs::paths;
use crate::model::{
    ReferenceProblem,
    declaration::{Category, Reason, State},
};
use crate::sources::{At, Discovery, Fact, json::Document};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Directories that can contain the manifest, in order of precedence.
const FOLDERS: [&str; 3] = [".zcode-plugin", ".claude-plugin", ".codex-plugin"];

const NAME_LENGTH: usize = 128;

/// The manifest's `userConfig` describes options the plugin asks the user to fill in. An invalid
/// declaration makes the entire plugin unusable.
const USER_CONFIG: Shape = Shape::Map(&Shape::Object(
    &[
        field("default", Shape::Scalar),
        field("description", Shape::Text),
        field("required", Shape::Switch),
        field("sensitive", Shape::Switch),
        field("title", Shape::Text),
        field(
            "type",
            Shape::Word(&["string", "number", "boolean", "directory", "file"]),
        ),
    ],
    Others::Ignored,
));

/// Registers manifests in the current layer, which is the plugin directory. Marks later manifests
/// as overridden by the first and uses `name` as the plugin name in the explanation.
pub(super) fn find(scan: &mut Discovery<'_>, name: &str) -> Option<usize> {
    let mut used: Option<usize> = None;
    for folder in FOLDERS {
        let place = format!("{folder}/plugin.json");
        let Some(file) = scan.register_file_index(&place, Category::Plugins) else {
            continue;
        };
        if scan.catalog.files[file].problem == Some(ReferenceProblem::BrokenLink) {
            // Treat a broken symbolic link as a missing manifest.
            scan.incomplete_source(file);
        } else if let Some(used) = used {
            let mut fact = Fact::new(
                Category::Plugins,
                name,
                State::Overridden,
                Reason::IgnoredCompatibilityFile,
                None,
            );
            fact.related = Some(used as u32);
            scan.record(file, fact);
        } else {
            used = Some(file);
        }
    }
    used
}

/// Returns the name from the manifest. A missing or malformed name yields no result and prevents
/// the plugin from loading.
pub(super) fn name(manifest: &Value) -> Option<&str> {
    let name = manifest.get("name")?.as_str()?.trim();
    let letter = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    let valid = name.len() <= NAME_LENGTH
        && name.bytes().next().is_some_and(letter)
        && name.bytes().all(|c| letter(c) || b"._-".contains(&c));
    valid.then_some(name)
}

/// Returns the name of the first field whose error makes the entire plugin unusable.
pub(super) fn mistake(manifest: &Value) -> Option<&'static str> {
    if name(manifest).is_none() {
        return Some("name");
    }
    manifest
        .get("userConfig")
        .is_some_and(|options| !fits(options, &USER_CONFIG, &mut Vec::new()))
        .then_some("userConfig")
}

/// Resolves a manifest path relative to the plugin directory. Returns no result if the path is
/// absolute or leaves the directory.
pub(super) fn inside(text: &str, folder: &Path) -> Option<PathBuf> {
    if Path::new(text).is_absolute() {
        return None;
    }
    let path = paths::normalize(&folder.join(text));
    path.strip_prefix(folder).ok().map(Path::to_path_buf)
}

/// Returns all strings in a path field. Accepts a string or a list and ignores other value types.
pub(super) fn listed<'a>(manifest: &'a Value, key: &str) -> Vec<(String, &'a str)> {
    match manifest.get(key) {
        Some(Value::String(text)) => vec![(format!("/{key}"), text)],
        Some(Value::Array(items)) => items
            .iter()
            .enumerate()
            .filter_map(|(n, v)| Some((format!("/{key}/{n}"), v.as_str()?)))
            .collect(),
        _ => Vec::new(),
    }
}

/// Locates a manifest field. If it's missing, walks up through its parents and finally falls back
/// to the start of the file.
pub(in super::super) fn location(doc: &Document, pointer: &str) -> At {
    let mut at = pointer;
    while !at.is_empty() {
        let found = doc.at_pointer(at);
        if !matches!(found, At::File) {
            return found;
        }
        at = at.rsplit_once('/').map_or("", |(parent, _)| parent);
    }
    At::Line(1)
}
