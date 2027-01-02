//! Handles reads when users expand resource folders or page through large files. Accepts only IDs
//! registered in this snapshot and rechecks directory and file versions on every read. The
//! directory registry lives in `reading/directory.rs`.

use std::path::Path;

use super::Scan;
use crate::fs::read_scope::FileType;
use crate::model::{
    DirectoryPage, DirectoryRow, DirectoryRowKind, FileOrigin, FilePage, FileState,
};
use crate::reading::directory::inspect;
use crate::sources::resource::{ReadPolicy, Source};
use crate::{Error, fs::disk, fs::paths, redact, sources::text};

/// Locates an open directory entry in a new snapshot.
mod selection;
pub use selection::ResourceReference;

/// The maximum number of entries per page. Real directories support additional pages.
const PAGE_ROWS: usize = 80;

impl Scan {
    /// Fetches one page using the directory ID registered in this snapshot. Associates permission,
    /// offline, and version errors with the current directory so the user can refresh and try
    /// again.
    pub fn directory_page(&self, id: &str, offset: u64) -> Result<DirectoryPage, Error> {
        self.checked_read(id, || {
            let directory = self
                .directory
                .folder(id)
                .ok_or_else(|| Error::UnknownFile(id.to_owned()))?;
            let changed = || Error::FileChanged {
                path: redact::mask(&self.roots.display(&directory.path)),
            };
            let unreadable = || Error::DirectoryUnavailable {
                path: redact::mask(&self.roots.display(&directory.path)),
            };
            let check = || {
                directory
                    .checked_handle()
                    .map_err(|_| unreadable())?
                    .ok_or_else(changed)
            };
            // Read names only from a directory that just passed the snapshot version check. Check
            // the original path again after reading the page.
            let handle = check()?;
            let names = directory
                .names
                .get_or_init(|| {
                    let mut names = disk::directory_names(handle)
                        .map_err(|error| error.kind())?
                        .collect::<Result<Vec<_>, _>>()
                        .map_err(|error| error.kind())?;
                    names.sort_unstable();
                    Ok(names)
                })
                .as_ref()
                .map_err(|_| unreadable())?;
            let start = usize::try_from(offset)
                .ok()
                .filter(|&n| n <= names.len())
                .ok_or_else(changed)?;
            let mut end = start;
            let mut rows = Vec::with_capacity(PAGE_ROWS);
            for name in &names[start..] {
                let child = directory.path.join(name);
                let inspected = inspect(&child);
                let folder = matches!(&inspected, Ok((FileType::Directory, _)));
                if !folder
                    && (directory.hidden_file(&child)
                        || inspected
                            .as_ref()
                            .is_ok_and(|(_, stamp)| directory.hidden_file(&stamp.real)))
                {
                    end += 1;
                    continue;
                }
                if rows.len() == PAGE_ROWS {
                    break;
                }
                end += 1;
                let id = directory.member_id(&child);
                let mut row = DirectoryRow {
                    place: id.clone(),
                    id,
                    name: redact::mask(&name.to_string_lossy()),
                    kind: DirectoryRowKind::Unavailable,
                    report_file: None,
                };
                if matches!(inspected, Err(paths::Unreachable::LinkLoop)) {
                    row.kind = DirectoryRowKind::Cycle;
                } else if let Ok((kind, stamp)) = inspected {
                    if directory.ancestors.contains(&stamp.real) {
                        row.kind = DirectoryRowKind::Cycle;
                    } else if !stamp.real.starts_with(&directory.root) {
                        row.kind = DirectoryRowKind::Outside;
                    } else if directory.permits(&child, &stamp, kind) {
                        if kind == FileType::Directory {
                            row.id = self
                                .directory
                                .add_directory(
                                    &child,
                                    &directory.root,
                                    &directory.ancestors,
                                    stamp,
                                    directory.scope.as_deref(),
                                )
                                .0;
                            row.kind = DirectoryRowKind::Folder;
                        } else {
                            row.kind = DirectoryRowKind::File;
                            row.report_file = match &directory.scope {
                                Some(scope) => self.registered_target(&child, scope),
                                None => self.index.by_path.get(&child).cloned(),
                            };
                            if row.report_file.is_none() {
                                self.directory.remember_file(
                                    row.id.clone(),
                                    child,
                                    stamp,
                                    directory.scope.is_some(),
                                );
                            }
                        }
                    }
                }
                rows.push(row);
            }
            check()?;
            Ok(DirectoryPage {
                rows,
                next: (end < names.len()).then_some(end as u64),
            })
        })
    }

    /// Reads a portion of a large file, an explicitly registered credential file, or a resource
    /// file the user just expanded. Accepts no path and can't grant credential access to an
    /// ordinary source.
    pub fn file_page(&self, id: &str, index: u64, reveal: bool) -> Result<FilePage, Error> {
        self.checked_read(id, || {
            let entry = self.files.get(id);
            let registered = entry.filter(|entry| {
                matches!(
                    entry.source,
                    Source::Disk {
                        policy: ReadPolicy::Registered(..),
                        ..
                    }
                )
            });
            let (path, stamp, private, scoped) = if let Some(entry) = entry {
                // Plists and system preferences require conversion before display. Paging through
                // the raw file when it exceeds the read limit would bypass conversion and expose
                // unmasked text.
                let pageable = entry.source.origin(false) == FileOrigin::Disk
                    && matches!(entry.state, FileState::TooLarge | FileState::PrivateText);
                if !pageable {
                    return Err(Error::NotText {
                        path: entry.source.display(&self.roots),
                    });
                }
                (
                    entry.source.disk_path().map(Path::to_owned),
                    entry.stamp.clone(),
                    entry.state == FileState::PrivateText,
                    false,
                )
            } else {
                let (path, stamp, scoped) = self
                    .directory
                    .file(id)
                    .ok_or_else(|| Error::UnknownFile(id.to_owned()))?;
                (Some(path), Some(stamp), false, scoped)
            };
            let (Some(path), Some(stamp)) = (path, stamp) else {
                return Err(Error::UnknownFile(id.to_owned()));
            };
            let display = redact::mask(&self.roots.display(&path));
            let check = || {
                if scoped && crate::sources::single_link(&stamp).is_err()
                    || registered.is_some_and(|entry| {
                        !entry.version_is_current(&entry.stamp, self.preferences.as_ref())
                    })
                {
                    return Err(Error::FileChanged {
                        path: display.clone(),
                    });
                }
                Ok(())
            };
            check()?;
            let prefix = self.directory.prefix(id);
            let mut page = text::file_page(&path, &stamp, private, index, reveal, &prefix)
                .map_err(|error| match error {
                    Error::FileChanged { .. } => Error::FileChanged {
                        path: display.clone(),
                    },
                    Error::NotText { .. } => Error::NotText {
                        path: display.clone(),
                    },
                    other => other,
                })?;
            check()?;
            page.path = display;
            Ok(page)
        })
    }
}
