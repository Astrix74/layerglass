//! Local references explicitly declared in configuration. Resolves only registered sources and
//! limits directories, types, depth, and total count. Leaves variables and remote URLs unexpanded.
use super::{Discovery, json, private_path};
use crate::model::declaration::{Reason, Scope};
use crate::{fs::disk, fs::paths, model::FileState};
use std::collections::hash_map::Entry;
use std::path::{Path, PathBuf};

/// Keeps the combined cost of several valid large files within a single scan's budget.
pub(crate) const MAX_INCLUDES: usize = 64;

/// Which additions to watch for dynamic declarations within an already approved root.
pub(crate) enum Watch {
    /// Watches only for a single name to reappear.
    File,
    /// A Markdown pattern that matches only one level.
    Markdown,
    /// An extension directory that explicitly requires recursion or discovery of entries in
    /// subdirectories.
    Tree,
}

/// A path explicitly specified by the tool. An environment variable pointing outside the allowed
/// scope can't count as unset. Falling back to the default directory still leaves a coverage gap.
pub(crate) enum ConfiguredPath {
    /// No path was specified, so the tool's default applies.
    Unset,
    /// An explicit candidate path. Installation detection and directory discovery each check
    /// whether it exists.
    Path(PathBuf),
    /// A specified path that can't be used safely.
    Restricted,
}

impl ConfiguredPath {
    /// Appends the tool-specific subpath while preserving authorization status.
    pub(crate) fn join(self, name: &str) -> Self {
        match self {
            Self::Path(dir) => Self::Path(dir.join(name)),
            other => other,
        }
    }

    /// Returns the candidate path and a flag indicating a coverage gap for the scan.
    pub(crate) fn parts(self) -> (Option<PathBuf>, bool) {
        match self {
            Self::Path(path) => (Some(path), false),
            Self::Restricted => (None, true),
            Self::Unset => (None, false),
        }
    }
}

/// Test system roots must never inherit paths from the host. Production reads only the environment
/// the running app actually received.
pub(crate) fn named_path(roots: &crate::Roots, name: &str) -> ConfiguredPath {
    if roots.system != Path::new("/") {
        return ConfiguredPath::Unset;
    }
    let Some(value) = std::env::var(name).ok().filter(|s| !s.is_empty()) else {
        return ConfiguredPath::Unset;
    };
    let path = roots.resolve(&value, &roots.home);
    if !(value.starts_with("~/") || Path::new(&value).is_absolute())
        || !path.starts_with(&roots.home)
        || path == roots.home
    {
        return ConfiguredPath::Restricted;
    }
    ConfiguredPath::Path(path)
}

/// Checks that `dir` is inside `base` and crosses no dependency directories, private data, or
/// unlisted hidden directories. Each tool supplies the allowed hidden directory names in `hidden`.
pub(crate) fn permitted(dir: &Path, base: &Path, hidden: &[&str]) -> bool {
    dir != base
        && !private_path(dir)
        && dir.strip_prefix(base).is_ok_and(|local| {
            local.components().all(|part| {
                let name = part.as_os_str().to_string_lossy();
                name != "node_modules"
                    && (!name.starts_with('.') || hidden.contains(&name.as_ref()))
            })
        })
}

impl Discovery<'_> {
    /// Verifies a directory declared in configuration, starts watching it, and returns its
    /// authorized scope. Chooses the first readable scope in `bases` that contains the directory.
    /// If the path crosses a link, the real location must also be in that scope. Returns the reason
    /// if the directory can't be read.
    pub(crate) fn declared_folder(
        &mut self,
        dir: &Path,
        bases: &[(Scope, &Path)],
        hidden: &[&str],
    ) -> Result<Scope, Reason> {
        let (scope, base) = bases
            .iter()
            .find(|(_, base)| permitted(dir, base, hidden))
            .ok_or(Reason::OutsideScope)?;
        self.watch_dynamic(dir, base, Watch::Tree);
        let real = paths::real_dir(dir).ok_or(Reason::IncompleteSource)?;
        if !permitted(&real, base, hidden) {
            return Err(Reason::OutsideScope);
        }
        Ok(*scope)
    }

    /// Marks newly registered files starting at `first` with the configuration `config` that
    /// declared them.
    pub(crate) fn declared_by(&mut self, first: usize, config: usize) {
        let source = self.catalog.files[config].path.clone();
        for row in &mut self.catalog.files[first..] {
            row.declared_by = Some(source.clone());
        }
    }

    /// Checks each level of the directory to watch. If it's missing, watches only the first missing
    /// component under the nearest existing parent. Prevents dynamic declarations from extending
    /// watches to the home folder, other projects, or link targets.
    pub(crate) fn watch_dynamic(&mut self, path: &Path, base: &Path, kind: Watch) {
        let Ok(relative) = path.strip_prefix(base) else {
            return;
        };
        if paths::real_dir(base).as_deref() != Some(base) {
            return;
        }
        let mut current = base.to_owned();
        for component in relative.components() {
            if !matches!(component, std::path::Component::Normal(_)) {
                return;
            }
            current.push(component);
            match disk::look(&current) {
                disk::Seen::Dir => {}
                disk::Seen::Missing => {
                    if self.catalog.awaited.len() < super::ENTRY_LIMIT {
                        self.catalog.awaited.push(current);
                    } else {
                        self.catalog.incomplete = true;
                    }
                    return;
                }
                _ => return,
            }
        }
        if self.roots.home.starts_with(&current) {
            return;
        }
        let paths = match kind {
            Watch::File => return,
            Watch::Markdown => &mut self.catalog.markdown_dirs,
            Watch::Tree => &mut self.catalog.trees,
        };
        if paths.len() < super::ENTRY_LIMIT {
            paths.push(current);
        } else {
            self.catalog.incomplete = true;
        }
    }

    /// File registration and tool discovery follow the same directory restrictions.
    pub(crate) fn named_path(&mut self, name: &str) -> Option<PathBuf> {
        let (path, restricted) = named_path(self.roots, name).parts();
        self.catalog.incomplete |= restricted;
        path
    }

    /// Prevents arbitrary configuration values from replacing a known default directory.
    pub(crate) fn named_home(&mut self, name: &str, default: &str) -> PathBuf {
        self.named_path(name)
            .unwrap_or_else(|| self.roots.home.join(default))
    }

    /// Rules and reports share the same verified source text within a scan.
    pub(crate) fn source(&mut self, i: usize) -> Option<&str> {
        self.read_source(i).ok()
    }

    /// Distinguishes read errors from format errors so configuration rules can determine whether a
    /// gap affects other layers.
    fn read_source(&mut self, i: usize) -> Result<&str, Reason> {
        let slot = match self.catalog.reads.entry(i) {
            Entry::Occupied(read) => return Ok(&read.into_mut().text),
            Entry::Vacant(slot) => slot,
        };
        let reg = self
            .catalog
            .registry
            .get(i)
            .and_then(Option::as_ref)
            .ok_or(Reason::IncompleteSource)?;
        // If a file exceeds its limit, record only its size. Unread content doesn't reduce the
        // budget for other files.
        if self.budget == 0
            || reg.stamp.size > self.budget.min(crate::fs::read_scope::MAX_FILE_BYTES)
        {
            self.catalog.incomplete = true;
            return Err(Reason::IncompleteSource);
        }
        let Some(value) = reg.read() else {
            self.catalog.incomplete = true;
            return Err(Reason::IncompleteSource);
        };
        self.budget = self.budget.saturating_sub(value.bytes);
        if value.state == FileState::Text {
            return Ok(&slot.insert(value).text);
        }
        self.catalog.incomplete = true;
        Err(if value.state == FileState::InvalidPlist {
            Reason::Malformed
        } else {
            Reason::IncompleteSource
        })
    }

    /// Requires an object regardless of the extension. Reports read and parse failures separately.
    /// Failed files can't override other declarations.
    pub(crate) fn json(&mut self, i: usize) -> Option<json::Document> {
        self.document(i, serde_json::Value::is_object)
    }

    /// Works like [`Self::json`] but also accepts lists and single values because a split file can
    /// replace any part of the document.
    pub(crate) fn fragment(&mut self, i: usize) -> Option<json::Document> {
        self.document(i, |_| true)
    }

    /// Marks the latest read as invalid and returns true when the tool is known to reject the
    /// malformed file. Returns false if the read failed for another reason.
    pub(crate) fn reject_malformed(&mut self, i: usize) -> bool {
        match self.catalog.files[i].facts.last_mut() {
            Some(fact) if fact.reason == Reason::Malformed => {
                fact.set(super::declarations::State::Invalid, Reason::Malformed, None);
                true
            }
            _ => false,
        }
    }

    /// Reads and parses a file. The `accepts` callback checks whether its content type is usable.
    fn document(
        &mut self,
        i: usize,
        accepts: fn(&serde_json::Value) -> bool,
    ) -> Option<json::Document> {
        let lang = self.catalog.registry[i]
            .as_ref()
            .map(super::Registered::lang);
        let read = match self.read_source(i) {
            Ok(raw) => json::settings(lang?, raw),
            Err(reason) => Err(reason),
        };
        match read {
            Ok(doc) if accepts(&doc.data) => return Some(doc),
            Ok(_) | Err(Reason::Malformed) => {}
            Err(_) => {
                self.incomplete_source(i);
                return None;
            }
        }
        self.catalog.incomplete = true;
        let kind = self.catalog.files[i].kind;
        let fact = super::Fact::new(
            kind,
            kind.key(),
            super::declarations::State::Unconfirmed,
            Reason::Malformed,
            None,
        );
        self.record(i, fact);
        None
    }
}
