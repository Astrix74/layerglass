//! Registers sources readers need for the current scan. Each source is read once, with
//! configuration parsing and masking applied consistently to its contents. Each registration
//! retains the associated kind.

use std::path::Path;
use std::rc::Rc;

use super::first_screen::first_screen;
use super::{Builder, FileEntry, OpenedRoot, Touched};
use crate::format::position::count;
use crate::fs::read_scope::MAX_FILE_BYTES;
use crate::model::{FileMeta, FileOrigin, FileState};
use crate::sources::resource::{ReadPolicy, Source};
use crate::sources::text;
use crate::sources::{Loaded, revision, structured};
use crate::{PreferenceKey, fs::paths, model::ids};

/// The size limit for reading files without a configuration tree in resource directories. The scan
/// registers larger files but defers reading their contents until the first open or search.
const MEMBER_BYTES: u64 = 64 * 1024;

impl Builder<'_> {
    /// Registers a regular file and returns its ID. Reads the contents on the first call and reuses
    /// the result for the rest of the scan.
    pub(crate) fn file(&mut self, path: &Path) -> String {
        self.source(
            Source::Disk {
                path: path.to_path_buf(),
                policy: ReadPolicy::Text,
            },
            None,
            false,
        )
    }

    /// Ensures a skill's switches, contents, and directory all come from the real entry point found
    /// during discovery. Reads direct members through the resource root handle. Opens the original
    /// path on Windows, for links, and when a directory can't be listed.
    pub(crate) fn skill_file(
        &mut self,
        path: &Path,
        expected: &Path,
        root: Option<&OpenedRoot>,
    ) -> Option<String> {
        let source = Source::Disk {
            path: path.to_owned(),
            policy: ReadPolicy::Text,
        };
        let id = source.id();
        if let Some(entry) = self.entries.get(&id) {
            // The discovery path may also come from this scan's cache. Even if another project
            // already used the contents, verify the current disk revision through the original
            // entry point.
            if !entry.version_is_current(&entry.stamp, self.preferences.as_ref())
                || entry
                    .stamp
                    .as_ref()
                    .is_some_and(|stamp| stamp.real != expected)
            {
                return None;
            }
            self.touch(&id);
            return Some(id);
        }
        #[cfg(unix)]
        let direct = root.and_then(|dir| text::read_child(path, &dir.real, &dir.handle));
        #[cfg(windows)]
        let direct: Option<text::Read> = None;
        let read = if let Some(read) = direct {
            read
        } else {
            // The parent directory may change targets during separate path resolution. Before and
            // after registration, verify that it still points to the same open directory.
            let changed = || root.is_some_and(|dir| !self.directory.current_root(&dir.id));
            if changed() {
                return None;
            }
            // Check the link's current location here. The check against `expected` below handles
            // changes of target.
            let fresh = crate::fs::disk::Remembering::pause();
            let read = source.read(self.preferences.as_ref());
            drop(fresh);
            if changed() {
                return None;
            }
            read
        };
        if read
            .stamp
            .as_ref()
            .is_some_and(|stamp| stamp.real != expected)
        {
            return None;
        }
        Some(self.source(source, Some(read), false))
    }

    /// Keeps a configuration directory that can't be checked under the current kind. Health can
    /// identify the affected scope, and the directory can be rediscovered after an external fix.
    pub(crate) fn unchecked_directory(&mut self, path: &Path) {
        // The default setup location is only a candidate. Until its local root is confirmed, don't
        // register a presumed subdirectory as an actual source.
        if !self.known_local_setup() {
            return;
        }
        let read = text::Read::blocked(FileState::UncheckedDirectory, 0);
        self.source(
            Source::Disk {
                path: path.to_owned(),
                policy: ReadPolicy::Metadata,
            },
            Some(read),
            false,
        );
        self.watch_reference(path);
    }

    /// Registers a credentials file the tool uses in its own setup directory. Returns only the byte
    /// count and distinguishes a missing file from an unreadable one.
    pub(crate) fn native_credentials(&mut self, path: &Path) -> Result<Option<u64>, FileState> {
        if !self.known_local_setup() {
            // The default configuration directory may not exist yet if there's only a global record
            // or a project.
            return if crate::fs::read_scope::allows(&self.config_dir)
                && paths::missing(&self.config_dir)
            {
                Ok(None)
            } else {
                Err(FileState::Unreadable)
            };
        }
        let read = match text::private_metadata(path) {
            Some(read) => read,
            None if matches!(
                paths::reference_file(path),
                Err((crate::model::ReferenceProblem::Missing, _))
            ) =>
            {
                return Ok(None);
            }
            None => text::Read::blocked(FileState::Unreadable, 0),
        };
        let size = if read.state == FileState::PrivateText {
            Ok(Some(read.bytes))
        } else {
            Err(read.state)
        };
        self.source(
            Source::Disk {
                path: path.to_owned(),
                policy: ReadPolicy::Text,
            },
            Some(read),
            false,
        );
        size
    }

    /// Uses the current operation's in-memory table to reject a candidate when mount information is
    /// insufficient. In that case, it skips even the metadata read for the candidate configuration
    /// root.
    fn known_local_setup(&self) -> bool {
        crate::fs::read_scope::allows(&self.config_dir)
            && paths::real_dir(&self.config_dir).is_some()
    }

    /// Registers a parsed view of a plist as JSON with a stable sort order. Both configuration
    /// values and line numbers come from this text.
    pub(crate) fn plist_file(&mut self, path: &Path) -> String {
        self.source(Source::Plist(path.to_path_buf()), None, false)
    }

    /// Registers a file for metadata display only. Opening it by ID, searching it, and revealing
    /// secrets all follow the same policy.
    pub(crate) fn metadata_file(&mut self, path: &Path) -> String {
        self.source(
            Source::Disk {
                path: path.to_path_buf(),
                policy: ReadPolicy::Metadata,
            },
            None,
            false,
        )
    }

    /// Adds only members that still belong to this resource root to the preview. The preview can't
    /// expose the contents of sources registered as metadata only.
    pub(crate) fn folder_file(&mut self, path: &Path, root: &Path) -> Option<String> {
        let source = |policy| Source::Disk {
            path: path.to_owned(),
            policy,
        };
        let text = source(ReadPolicy::Text);
        for id in [source(ReadPolicy::Metadata).id(), text.id()] {
            let Some(entry) = self.entries.get(&id) else {
                continue;
            };
            if let Some(stamp) = &entry.stamp {
                if !stamp.real.starts_with(root) || !stamp.is_current(path) {
                    return None;
                }
            } else {
                // Even without a content revision, verify that the source is still a regular file
                // inside the root.
                paths::resource_member(path, root, crate::fs::read_scope::FileType::RegularFile)?;
            }
            self.touch(&id);
            return Some(id);
        }
        let limit = if structured(text.lang()) {
            MAX_FILE_BYTES
        } else {
            MEMBER_BYTES
        };
        let read = text::preview_member(path, root, limit)?;
        Some(self.source(text, Some(read), false))
    }

    /// Registers a fixed preference key. Returns `None` if it's absent. An existing key with an
    /// invalid type or encoding still registers as an unreadable source.
    pub(crate) fn preference_file(&mut self, key: PreferenceKey) -> Option<String> {
        let source = Source::Preference(key);
        if self.entries.contains_key(&source.id()) {
            return Some(self.source(source, None, false));
        }
        if self.absent_preferences.contains(&key) {
            return None;
        }
        let Some(value) = self.preferences.read(key) else {
            self.absent_preferences.insert(key);
            return None;
        };
        let forced = value.forced;
        let read = Source::read_preference(Some(value));
        Some(self.source(source, Some(read), forced))
    }

    /// Returns a registered source's identity. Settings rules use it to determine whether a system
    /// preference is enforced.
    pub(crate) fn origin(&self, id: &str) -> Option<&FileOrigin> {
        self.metas
            .iter()
            .find(|meta| meta.id == id)
            .map(|meta| &meta.origin)
    }

    /// Reuses the source ID when the same file appears in different projects or kinds and records
    /// whether it applies in the current context.
    pub(crate) fn touch(&mut self, file: &str) {
        self.touched.push(Touched {
            file: file.to_owned(),
            kind: self.reading,
            idle: self.idle,
        });
    }

    /// Registers a source and reuses the contents and source status from the first read. `read`
    /// retains the file revision or preference query result the rules used.
    pub(crate) fn source(
        &mut self,
        source: Source,
        read: Option<text::Read>,
        forced: bool,
    ) -> String {
        let id = source.id();
        self.touch(&id);
        // A large file in a resource directory may have only its revision registered. Read its
        // contents here if the rules need them.
        let unread = self
            .entries
            .get(&id)
            .is_some_and(|entry| entry.deferred && entry.source.registered_scope().is_none());
        if self.entries.contains_key(&id) && !unread {
            return id;
        }
        // Only registered sources the rules haven't read in full count against the preview budget.
        let registered = matches!(
            source,
            Source::Disk {
                policy: ReadPolicy::Registered(..),
                ..
            }
        );
        let mut read = read.unwrap_or_else(|| {
            if let Source::Disk {
                policy: ReadPolicy::Registered(_, Some(entry)),
                ..
            } = &source
            {
                let stamp = &entry.stamp;
                if stamp.size > self.preview_bytes_left {
                    return text::Read::later(stamp.clone());
                }
                self.preview_bytes_left -= stamp.size;
            }
            source.read(self.preferences.as_ref())
        });
        let deferred = read.later;
        let path = source.disk_path();
        let resolved = read
            .stamp
            .as_ref()
            .map(|stamp| stamp.real.clone())
            .or_else(|| path.filter(|_| !registered).and_then(paths::follow));
        if let (Some(path), Some(real)) = (path, &resolved)
            && real != path
        {
            self.folder_links.note(path, self.roots);
        }
        let link_to = path
            .filter(|path| {
                if registered {
                    resolved.as_ref().is_some_and(|real| real != *path)
                } else {
                    crate::fs::disk::is_link(path)
                }
            })
            .and(resolved.as_ref())
            .map(|real| self.roots.display(real));
        // Identify files by canonical path and preferences by domain and key. One physical object
        // can have several paths. Prefer a verified handle's identity to avoid grouping distinct
        // copies with identical contents.
        let real = read
            .stamp
            .as_ref()
            .map(|stamp| {
                let (volume, object) = stamp.identity();
                ids::id('o', &[&volume.to_string(), &object.to_string()])
            })
            .or_else(|| {
                resolved
                    .as_ref()
                    .map(|real| ids::id('f', &[&Self::key(real)]))
            })
            .unwrap_or_else(|| id.clone());
        let lang = source.lang();
        let (parsed, secrets, error) = if deferred {
            (None, Vec::new(), None)
        } else {
            source.parse(&mut read)
        };
        let shown = text::shown(&read.text);
        let preview = if matches!(
            &source,
            Source::Disk {
                policy: ReadPolicy::Text | ReadPolicy::Registered(..),
                ..
            }
        ) && read.stamp.is_some()
            && read.state == FileState::Text
        {
            first_screen(shown, &secrets)
        } else {
            None
        };
        let seen = if deferred && let Some(stamp) = &read.stamp {
            ids::id('r', &[&id, &stamp.page_version()])
        } else {
            revision(&read)
        };
        let meta = FileMeta {
            id: id.clone(),
            real,
            path: source.display(self.roots),
            name: source.name(),
            origin: source.origin(forced),
            lang,
            state: read.state,
            lines: text::line_count(&read.text),
            bytes: count(read.bytes),
            secrets: count(secrets.len()),
            link_to,
            revision: seen.clone(),
            role: None,
            error,
            definition_issues: Vec::new(),
        };
        match self.metas.iter_mut().find(|known| unread && known.id == id) {
            Some(known) => *known = meta,
            None => self.metas.push(meta),
        }
        self.entries.insert(
            id.clone(),
            FileEntry {
                deferred,
                source,
                lang,
                role: None,
                credential: false,
                preview,
                state: read.state,
                revision: seen,
                stamp: read.stamp,
            },
        );
        if !deferred && read.state == FileState::Text {
            self.loaded
                .insert(id.clone(), Rc::new(Loaded::new(read.text, parsed, secrets)));
        }
        id
    }
}
