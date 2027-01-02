//! Reads versions from Homebrew and official installer directories and compares version numbers.
//! Global npm packages are covered in `npm_globals.rs` and the Codex plugin cache in
//! `tools/codex/plugins`.

use std::path::{Path, PathBuf};

use crate::fs::paths::{self, Roots};
use crate::fs::read_scope::Entries;

#[cfg(test)]
#[path = "../../tests/unit/sources/versions.rs"]
mod tests;

/// Two possible Homebrew locations relative to the file system root. The default is `/opt/homebrew`
/// on Apple silicon Macs and `/usr/local` on Intel Macs.
pub(super) const HOMEBREW: [&str; 2] = ["opt/homebrew", "usr/local"];

/// Finds the version installed by a Homebrew cask. Homebrew keeps a directory for each installed
/// version at `<prefix>/Caskroom/<cask>/<version>`. Takes the newest version there. Tries both
/// prefixes and each possible cask name in `casks` in order, stopping at the first readable
/// version.
pub(crate) fn from_homebrew(roots: &Roots, casks: &[&str]) -> Option<String> {
    HOMEBREW.iter().find_map(|prefix| {
        casks
            .iter()
            .find_map(|cask| newest(&roots.system_path(&format!("{prefix}/Caskroom/{cask}"))))
    })
}

/// Accepts only short version numbers to avoid echoing credentials or control characters planted in
/// a manifest.
pub(crate) fn version(raw: &str) -> Option<String> {
    let v = raw.trim_start_matches('v');
    (v.len() <= 48
        && v.starts_with(|c: char| c.is_ascii_digit())
        && v.contains('.')
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_+".contains(&b))
        && crate::redact::mask(v) == v)
        .then(|| v.to_string())
}

/// Returns the location and version number of a CLI installed by the official installer under
/// `~/.local/share/<command>/versions`. The launch link `launcher` points to a `<version>` entry
/// that may be the program itself or another link to the executable in an app bundle. Uses the
/// first direct entry matching the version format and skips intervening aliases. See
/// <https://code.claude.com/docs/en/setup>.
pub(crate) fn from_installer(
    roots: &Roots,
    command: &str,
    launcher: &Path,
) -> Option<(PathBuf, String)> {
    let share = roots.home.join(".local/share");
    let folder = paths::real_dir(&share.join(command).join("versions"))?;
    let program = paths::real_file(launcher)?;
    let mut passed = Vec::new();
    paths::follow_recording_links(launcher, &mut Entries::default(), |link| {
        passed.push(link.to_owned());
    })
    .ok()?;
    passed.push(program);
    passed
        .into_iter()
        .filter(|path| path.parent() == Some(folder.as_path()))
        .find_map(|entry| {
            let label = version(entry.file_name()?.to_str()?)?;
            let release = label.split(['-', '+']).next()?;
            let numeric = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
            (release.contains('.') && release.split('.').all(numeric)).then_some((entry, label))
        })
}

/// Checks whether the installed version is no newer than `verified`. Treats unrecognized versions
/// as newer.
pub(crate) fn up_to(version: &str, verified: [u32; 3]) -> bool {
    let mut parts = version
        .trim_start_matches('v')
        .split(['.', '-'])
        .map(|part| part.parse().ok());
    let mut next = || parts.next().flatten();
    let installed = (|| Some([next()?, next()?, next()?]))();
    installed.is_some_and(|installed: [u32; 3]| installed <= verified)
}

/// Finds the local subdirectory with the highest version number. Considers only directories whose
/// names start with a digit. As described in [`version_key`], `2.1.10` is newer than both `2.1.9`
/// and `2.1.10-beta.1`. Returns `None` if the directory can't be read.
pub(crate) fn newest(dir: &Path) -> Option<String> {
    // After following links, verify that the directory is on a local volume before checking
    // available versions.
    let names = crate::fs::disk::read_dir(&paths::real_dir(dir)?)
        .ok()?
        .flatten()
        .map(|name| name.to_string_lossy().into_owned());
    // When versions differ only in build metadata after `+`, break ties by name so directory
    // listing order doesn't affect the result.
    names
        .filter(|n| n.starts_with(|c: char| c.is_ascii_digit()))
        .filter(|n| paths::real_dir(&dir.join(n)).is_some())
        .max_by_key(|n| (version_key(n), n.clone()))
}

/// Computes a sort key where larger keys mean newer versions. Follows semver precedence
/// (<https://semver.org/#spec-item-11>). Compares release numbers component by component. For equal
/// numbers, a release outranks a prerelease. For two prereleases, compares the components after
/// `-`. Ignores build metadata after `+`. Splits release numbers on `.` and `_` and treats
/// nonnumeric components as 0 so Homebrew revisions such as `_1` sort after the original version.
pub(super) fn version_key(name: &str) -> VersionKey {
    let name = name.split('+').next().unwrap_or(name);
    let (release, pre) = match name.split_once('-') {
        Some((release, pre)) => (release, Some(pre)),
        None => (name, None),
    };
    let numbers = release
        .split(['.', '_'])
        .map(|p| p.parse::<u64>().unwrap_or(0))
        .collect();
    let pre_parts = pre
        .map(|p| p.split('.').map(PreRelease::of).collect())
        .unwrap_or_default();
    // For a given version number, the release sorts after the prerelease.
    (numbers, pre.is_none(), pre_parts)
}

/// Sorts by numeric version components, then release status, then prerelease identifiers.
pub(super) type VersionKey = (Vec<u64>, bool, Vec<PreRelease>);

/// Dot-separated prerelease identifiers. Under semantic versioning, numeric components sort before
/// components containing letters.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum PreRelease {
    /// A digits-only component compared numerically, so `rc.10` is newer than `rc.2`.
    Number(u64),
    /// A component containing other characters, compared character by character.
    Text(String),
}

impl PreRelease {
    /// Classifies `part` as a numeric or text component.
    fn of(part: &str) -> Self {
        match part.parse::<u64>() {
            Ok(n) => Self::Number(n),
            Err(_) => Self::Text(part.to_owned()),
        }
    }
}
