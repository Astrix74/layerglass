//! A native plugin manifest can use `skills` to name a `SKILL.md` file, its containing folder, or a
//! directory of such folders. See <https://antigravity.google/docs/build-plugins/>.
use super::super::layers::Tier;
use super::super::sources::{SKILL, Sources};
use crate::fs::paths;
use crate::sources::{Discovery, references::MAX_INCLUDES};
use serde_json::Value;
use std::collections::HashSet;
use std::path::Path;

/// The plugin's default skills directory.
pub(super) const FOLDER: &str = "skills";

/// Looks for skills named in the manifest starting at the plugin root. Directories and links
/// beneath them must stay inside the plugin. The manifest can name the default directory too.
/// Explicit references take precedence.
pub(super) fn named(
    scan: &mut Discovery<'_>,
    sources: &mut Sources,
    tier: Tier,
    written: Option<&Value>,
) {
    let Some(written) = written else { return };
    let root = scan.root.clone();
    let mut seen = HashSet::new();
    let entries = written
        .as_array()
        .map_or(std::slice::from_ref(written), Vec::as_slice);
    if entries.len() > MAX_INCLUDES {
        scan.catalog.incomplete = true;
    }
    for path in entries.iter().take(MAX_INCLUDES).filter_map(Value::as_str) {
        if path.trim().is_empty()
            || Path::new(path).is_absolute()
            || path == "~"
            || path.starts_with("~/")
        {
            continue;
        }
        let target = scan.roots.resolve(path, &root);
        let folder = match target.parent() {
            Some(parent) if target.ends_with(SKILL) => parent,
            _ => target.as_path(),
        };
        // The plugin root can itself be a skill. It has already been checked.
        if folder != root
            && scan
                .declared_folder(folder, &[(scan.scope, &root)], &[])
                .is_err()
        {
            continue;
        }
        // A folder containing its own `SKILL.md` is a skill, so stop searching there. Also stop if
        // the explicitly named file is missing.
        let nested = paths::real_file(&folder.join(SKILL)).is_none();
        if nested && target.ends_with(SKILL) {
            continue;
        }
        if let Some(real) = paths::real_dir(folder)
            && seen.insert(real)
            && let Ok(local) = folder.strip_prefix(&root)
            && let Some(dir) = local.to_str()
        {
            sources.plugin_skills(scan, dir, tier, nested);
        }
    }
}
