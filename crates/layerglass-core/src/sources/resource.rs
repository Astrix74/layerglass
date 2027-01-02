//! The source behind a registered ID. Regular files, parsed plists, and system preferences all
//! yield a `text::Read` so they share the existing configuration tree, masking, versioning, and
//! search logic. Disk paths come only from `disk_path` so preference keys can never be mistaken for
//! paths.

use super::{plist, preference_text};
use std::path::{Path, PathBuf};

use crate::fs::paths::Roots;
use crate::model::{FileOrigin, Lang};
use crate::sources::preferences::{PreferenceKey, PreferenceValue, Preferences};
use crate::{model::ids, redact, sources::text};

/// Whether the contents of a file on disk can be read.
#[derive(Clone)]
pub(crate) enum ReadPolicy {
    /// Ordinary text reads with size, format, and credential checks.
    Text,
    /// Records only the name, path, and size. Opening, searching, and revealing secrets never
    /// expose the body.
    Metadata,
    /// Isolates reads by tool, configuration directory, and grant version. Provides only an error
    /// status if registration fails.
    Registered(String, Option<Box<crate::sources::Registered>>),
}

#[cfg(test)]
#[path = "../../tests/unit/sources/resource.rs"]
mod tests;

/// The configuration source and read policy behind this ID.
#[derive(Clone)]
pub(crate) enum Source {
    /// A regular file on disk and the policy for reading its contents.
    Disk {
        /// The path as written. Each read resolves symbolic links and rechecks mount status.
        path: PathBuf,
        policy: ReadPolicy,
    },
    /// JSON configuration parsed from a plist on disk.
    Plist(PathBuf),
    /// One of two fixed system preference keys.
    Preference(PreferenceKey),
}

impl Source {
    /// The source's stable identity. Ordinary files retain their original path identity. Other
    /// representations explicitly include the source kind.
    pub(crate) fn key(&self) -> String {
        match self {
            Self::Disk {
                path,
                policy: ReadPolicy::Text,
            } => path.to_string_lossy().into_owned(),
            Self::Disk {
                path,
                policy: ReadPolicy::Registered(scope, _),
            } => format!("adapter:{scope}:{}", path.to_string_lossy()),
            Self::Disk { path, .. } => format!("metadata:{}", path.to_string_lossy()),
            Self::Plist(path) => format!("plist:{}", path.to_string_lossy()),
            Self::Preference(key) => format!("preference:{}:{}", key.domain(), key.key()),
        }
    }

    /// The report's stable file ID persists across changes to the source content.
    pub(crate) fn id(&self) -> String {
        ids::id('f', &[&self.key()])
    }

    /// Returns the source's disk path when present for use in watches, relative references, and
    /// path canonicalization.
    pub(crate) fn disk_path(&self) -> Option<&Path> {
        match self {
            Self::Disk { path, .. } | Self::Plist(path) => Some(path),
            Self::Preference(_) => None,
        }
    }

    /// Groups tool-specific sources by setup and grant ID. Ordinary sources can be opened from any
    /// tool.
    pub(crate) fn registered_scope(&self) -> Option<&str> {
        match self {
            Self::Disk {
                policy: ReadPolicy::Registered(scope, _),
                ..
            } => Some(scope),
            _ => None,
        }
    }

    /// When several representations share a registered path, relative file links prefer the parsed
    /// view, then the original text, then the metadata-only view.
    pub(crate) fn reference_rank(&self) -> u8 {
        match self {
            Self::Plist(_) => 0,
            Self::Disk {
                policy: ReadPolicy::Text,
                ..
            } => 1,
            Self::Disk {
                policy: ReadPolicy::Metadata,
                ..
            } => 2,
            Self::Preference(_) => 3,
            Self::Disk {
                policy: ReadPolicy::Registered(..),
                ..
            } => 4,
        }
    }

    /// The source location shown in the interface. Preferences show the actual domain and key. Disk
    /// paths abbreviate the home folder.
    pub(crate) fn display(&self, roots: &Roots) -> String {
        match self {
            Self::Preference(key) => format!("{} / {}", key.domain(), key.key()),
            _ => self
                .disk_path()
                .map(|path| roots.display(path))
                .unwrap_or_default(),
        }
    }

    /// The source's short name. Preferences use the actual key name.
    pub(crate) fn name(&self) -> String {
        match self {
            Self::Preference(key) => key.key().to_owned(),
            _ => self
                .disk_path()
                .and_then(Path::file_name)
                .map(|name| redact::mask(&name.to_string_lossy()))
                .unwrap_or_default(),
        }
    }

    /// The format used for subsequent parsing. Plists provide JSON and preferences provide TOML.
    pub(crate) fn lang(&self) -> Lang {
        match self {
            Self::Disk {
                policy: ReadPolicy::Registered(_, Some(entry)),
                ..
            } => entry.lang(),
            Self::Disk { path, .. } => text::lang(path),
            Self::Plist(_) => Lang::Json,
            Self::Preference(_) => Lang::Toml,
        }
    }

    /// Records the content's source in the report along with whether the preference was forced
    /// during this scan.
    pub(crate) fn origin(&self, forced: bool) -> FileOrigin {
        match self {
            Self::Disk {
                policy: ReadPolicy::Registered(_, Some(entry)),
                ..
            } if entry.plist() => FileOrigin::Plist,
            Self::Disk { .. } => FileOrigin::Disk,
            Self::Plist(_) => FileOrigin::Plist,
            Self::Preference(key) => FileOrigin::Preference {
                domain: key.domain().to_owned(),
                key: key.key().to_owned(),
                forced,
            },
        }
    }

    /// Rereads the current text from the source. Preference query results live only for this call.
    pub(crate) fn read(&self, preferences: &dyn Preferences) -> text::Read {
        match self {
            Self::Disk {
                path,
                policy: ReadPolicy::Text,
            } => text::read(path),
            Self::Disk {
                path,
                policy: ReadPolicy::Metadata,
            } => text::metadata_only(path),
            Self::Disk {
                policy: ReadPolicy::Registered(_, entry),
                ..
            } => entry
                .as_ref()
                .and_then(|e| e.read())
                .unwrap_or_else(|| text::Read::blocked(crate::model::FileState::Unreadable, 0)),
            Self::Plist(path) => plist::read(path),
            Self::Preference(key) => Self::read_preference(preferences.read(*key)),
        }
    }

    /// Reuses the value just read when registering a preference so the text and forced status come
    /// from the same query.
    pub(crate) fn read_preference(value: Option<PreferenceValue>) -> text::Read {
        preference_text::read(value)
    }
}
