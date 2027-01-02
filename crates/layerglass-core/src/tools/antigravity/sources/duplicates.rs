//! Chooses which entry to keep when a skill package has several versions, a plugin has several
//! manifests, or multiple paths lead to the same file.
use super::{Entry, PLUGIN, Sources};
use crate::model::declaration::{Reason, State};
use crate::sources::{Discovery, Fact};
use std::path::{Path, PathBuf};

const STABLE: &str = "stable";

impl Sources {
    /// Keeps only the first entry in a directory and marks the others as superseded by it.
    pub(super) fn keep_first(
        &mut self,
        scan: &mut Discovery<'_>,
        items: Vec<Entry>,
        reason: Reason,
    ) {
        let mut kept: Option<(PathBuf, usize)> = None;
        for entry in items {
            match &kept {
                Some((local, first)) if *local == entry.local => {
                    let mut fact = Fact::new(
                        entry.kind,
                        &entry.local.to_string_lossy(),
                        State::Overridden,
                        reason,
                        None,
                    );
                    fact.related = Some(*first as u32);
                    scan.record(entry.file, fact);
                }
                _ => {
                    kept = Some((entry.local.clone(), entry.file));
                    self.entries.push(entry);
                }
            }
        }
    }

    /// Several plugin sources can point to the same file on disk. Keeps only the entry from the
    /// earliest source and marks other paths as aliases.
    pub(in crate::tools::antigravity) fn settle(&mut self, scan: &Discovery<'_>, plugin: usize) {
        let (mut own, rest): (Vec<Entry>, Vec<Entry>) = std::mem::take(&mut self.entries)
            .into_iter()
            .partition(|entry| entry.owner() == Some(plugin));
        own.sort_by_key(|entry| entry.source);
        self.entries = rest;
        let first = self.entries.len();
        for mut entry in own {
            let kept = || {
                self.entries[first..]
                    .iter()
                    .filter(|kept| kept.kind == entry.kind)
            };
            // The same path can appear both in the default directory and in a manifest.
            if kept().any(|kept| kept.file == entry.file) {
                continue;
            }
            let original = kept().find(|kept| scan.same_file(kept.file, entry.file));
            entry.alias_of = original.map(|kept| kept.file);
            self.entries.push(entry);
        }
    }
}

/// A version in a skill package. The `stable` version takes precedence over any numbered version.
/// Numbers may have a `v` prefix.
pub(in crate::tools::antigravity) fn version(dir: &Path) -> Option<(bool, semver::Version)> {
    let name = dir.file_name()?.to_str()?;
    if name == STABLE {
        return Some((true, semver::Version::new(0, 0, 0)));
    }
    let number = semver::Version::parse(name.strip_prefix('v').unwrap_or(name)).ok()?;
    Some((false, number))
}

/// The priority of a `SKILL.md` in a skill package. A file directly in the directory comes first,
/// followed by files ranked by version.
pub(super) fn preference(path: &Path) -> (bool, Option<(bool, semver::Version)>) {
    let version = path.parent().and_then(version);
    (version.is_none(), version)
}

/// Whether the manifest is in a dedicated subdirectory of the plugin directory.
pub(super) fn inner_manifest(path: &Path) -> bool {
    PLUGIN
        .iter()
        .any(|name| name.contains('/') && path.ends_with(name))
}

/// The manifest's position in [`PLUGIN`]. Checks dedicated subdirectories first because those paths
/// also end in `plugin.json`.
pub(in crate::tools::antigravity) fn manifest_rank(path: &Path) -> usize {
    if inner_manifest(path) {
        PLUGIN
            .iter()
            .position(|name| name.contains('/') && path.ends_with(name))
            .unwrap_or(PLUGIN.len())
    } else {
        1
    }
}
