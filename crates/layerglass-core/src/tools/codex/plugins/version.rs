//! Selects a single cache entry for the plugin registry. The manifest and all components share this
//! directory. Based on core-plugin-common/src/installed.rs in Codex 0.177.3.
use crate::{fs::disk, fs::paths};
use semver::Version;
use std::path::{Path, PathBuf};

/// Accepts only real subdirectories of the cache and never follows a symbolic link named after a
/// version. Retains the plugin entry to locate its source later.
pub(super) fn active(plugin: &Path) -> Option<PathBuf> {
    let real = paths::real_dir(plugin)?;
    let mut names = Vec::new();
    for entry in disk::read_dir(&real).ok()?.flatten() {
        let Ok(name) = entry.into_string() else {
            continue;
        };
        if matches!(name.as_str(), "" | "." | "..")
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.+".contains(&b))
            || disk::look(&real.join(&name)) != disk::Seen::Dir
        {
            continue;
        }
        if name == "local" {
            return Some(plugin.join(name));
        }
        names.push(name);
    }
    // Compare the original names when standard versions and other valid tags mix. Compare pairs
    // directly because a sort requires a total order.
    let compare = |a: &String, b: &String| match (Version::parse(a), Version::parse(b)) {
        (Ok(left), Ok(right)) => left.cmp(&right),
        _ => a.cmp(b),
    };
    let winner = names.iter().max_by(|a, b| compare(a, b))?;
    // Mixed comparisons can form a cycle. If there's no clear single maximum, keep
    // `InstallationUnknown` to avoid guessing the plugin's source.
    names
        .iter()
        .all(|other| !compare(winner, other).is_lt())
        .then(|| plugin.join(winner))
}
