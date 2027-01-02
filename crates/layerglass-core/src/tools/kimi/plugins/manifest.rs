//! Locates and checks the plugin manifest. Uses `kimi.plugin.json` at the plugin root or
//! `.kimi-plugin/plugin.json` if the first file is missing. All manifest paths must start with `./`
//! and stay inside the plugin.
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/plugin/app/manifest.ts>
use super::folder_name;
use crate::fs::paths;
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{At, Discovery, Fact, TreeRules, json::Document};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Manifest paths relative to the plugin directory, in descending order of priority.
pub(in super::super) const NAMES: [&str; 2] = ["kimi.plugin.json", ".kimi-plugin/plugin.json"];

/// A plugin on disk.
pub(in super::super) struct Found {
    pub folder: PathBuf,
    pub file: usize,
}

/// Registers manifests for each plugin directory under `dir` in the current layer. If a directory
/// contains both manifests, uses only the first and explains why the other was skipped.
pub(in super::super) fn find(scan: &mut Discovery<'_>, dir: &str) -> Vec<Found> {
    let first = scan.catalog.files.len();
    let rules = TreeRules {
        max_depth: Some(2),
        accepts: |path, depth| {
            NAMES
                .iter()
                .any(|name| path.ends_with(name) && depth == name.split('/').count())
        },
        ..TreeRules::new(&["kimi.plugin.json", "plugin.json"])
    };
    scan.tree(dir, Category::Plugins, rules);
    let mut manifests: Vec<(PathBuf, usize, usize)> = (first..scan.catalog.files.len())
        .filter_map(|file| {
            let path = &scan.catalog.paths[file];
            let rank = NAMES.iter().position(|name| path.ends_with(name))?;
            let folder = path.ancestors().nth(NAMES[rank].split('/').count())?;
            Some((folder.to_path_buf(), rank, file))
        })
        .collect();
    manifests.sort();
    let mut found: Vec<Found> = Vec::new();
    for (folder, _, file) in manifests {
        match found.last() {
            Some(used) if used.folder == folder => shadowed(scan, file, used),
            _ => found.push(Found { folder, file }),
        }
    }
    found
}

/// Explains that the higher-priority manifest `used` in the same plugin overrides this manifest.
pub(super) fn shadowed(scan: &mut Discovery<'_>, file: usize, used: &Found) {
    let mut fact = Fact::new(
        Category::Plugins,
        &folder_name(&used.folder),
        State::Overridden,
        Reason::IgnoredCompatibilityFile,
        None,
    );
    fact.related = Some(used.file as u32);
    scan.record(file, fact);
}

/// The name in the manifest. Returns no result if the name is missing or malformed. Kimi won't load
/// such a plugin.
pub(super) fn name(manifest: &Value) -> Option<&str> {
    let name = manifest.get("name")?.as_str()?.trim();
    let part = |text: &str| {
        !text.is_empty()
            && text
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    };
    // Dots separate name segments. An optional `@` and source can follow the name.
    let (local, origin) = match name.split_once('@') {
        Some((local, origin)) => (local, Some(origin)),
        None => (name, None),
    };
    (local.split('.').all(part) && origin.is_none_or(part)).then_some(name)
}

/// Returns the field name for the first error that prevents the entire plugin from loading.
/// Excludes missing directories and individual server or hook errors because they affect only those
/// entries.
pub(super) fn mistake(manifest: &Value, folder: &Path) -> Option<&'static str> {
    if name(manifest).is_none() {
        return Some("name");
    }
    ["skills", "agents"]
        .into_iter()
        .find(|key| listed(manifest, key, folder).is_none_or(|list| list.contains(&None)))
}

/// All locations in a path field relative to the plugin directory. Accepts a string or list of
/// strings and returns no result for other types. Unusable entries have no value. A missing field
/// yields an empty list.
pub(super) fn listed(manifest: &Value, key: &str, folder: &Path) -> Option<Vec<Option<PathBuf>>> {
    let texts = match manifest.get(key) {
        None => return Some(Vec::new()),
        Some(Value::String(text)) => vec![text.as_str()],
        Some(Value::Array(items)) => items.iter().map(Value::as_str).collect::<Option<_>>()?,
        Some(_) => return None,
    };
    Some(texts.into_iter().map(|text| inside(text, folder)).collect())
}

/// Converts a manifest path to a location relative to the plugin directory. Returns no result if
/// the path lacks the `./` prefix or leads outside the plugin after resolving links.
pub(in super::super) fn inside(text: &str, folder: &Path) -> Option<PathBuf> {
    if !text.starts_with("./") {
        return None;
    }
    let path = paths::normalize(&folder.join(text));
    let local = path.strip_prefix(folder).ok()?.to_path_buf();
    let kept = match (paths::follow(&path), paths::real_dir(folder)) {
        (Some(real), Some(root)) => real.starts_with(root),
        // The caller skips missing locations.
        _ => true,
    };
    kept.then_some(local)
}

/// The field's location in the manifest, or the start of the manifest if the field is missing.
pub(super) fn location(doc: &Document, key: &str) -> At {
    doc.at(&[key]).or_else(|| At::Line(1))
}
