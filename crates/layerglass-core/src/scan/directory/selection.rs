//! Retains the source only for the individual entry the user opened in a component directory so
//! reading can safely resume in a new snapshot.
use super::Scan;
use crate::fs::read_scope::FileType;
use crate::model::FilePage;
use crate::reading::directory::inspect;
use crate::{Error, redact};
use std::path::PathBuf;

/// Keeps the root ID, entry ID, and original path across a refresh without retaining the old
/// snapshot or plaintext.
#[derive(Clone)]
pub struct ResourceReference {
    root: String,
    /// The selected entry's ID. The interface can't construct paths.
    id: String,
    /// Preserves the alias path. Each new registration must verify that it still lies within the
    /// current root.
    path: PathBuf,
}

impl Scan {
    /// Saves minimal source information when a directory entry opens. The component root and the
    /// file beneath it must both be registered in this snapshot.
    pub fn resource_reference(&self, root: &str, id: &str) -> Result<ResourceReference, Error> {
        // When the main thread selects an entry, check only its in-memory identity. Don't inspect
        // the mount table or open a directory here. The reference alone can't read a file. The
        // background call to `resource_page` must still revalidate the directory and file against
        // the current snapshot.
        let missing = || Error::UnknownFile(id.to_owned());
        if !self.access_active() {
            return Err(missing());
        }
        let folder = self.directory.folder(root).ok_or_else(missing)?;
        let (path, stamp, _) = self.directory.file(id).ok_or_else(missing)?;
        if !self.access_active()
            || folder.ancestors.len() != 1
            || !path.starts_with(&folder.path)
            || !stamp.real.starts_with(&folder.root)
            || folder.member_id(&path) != id
        {
            return Err(missing());
        }
        Ok(ResourceReference {
            root: root.to_owned(),
            id: id.to_owned(),
            path,
        })
    }

    /// Confirms in the refreshed snapshot that the directory is still registered and the link still
    /// resolves within its root. Selecting an external file in an older snapshot doesn't grant
    /// access here.
    pub fn resource_page(
        &self,
        file: &ResourceReference,
        index: u64,
        reveal: bool,
    ) -> Result<FilePage, Error> {
        self.checked_read(&file.id, || {
            let directory = self
                .directory
                .selected_root(&file.root)
                .ok_or_else(|| Error::UnknownFile(file.id.clone()))?;
            if self.directory.file(&file.id).is_none() {
                let changed = || Error::FileChanged {
                    path: redact::mask(&self.roots.display(&file.path)),
                };
                let check = || {
                    directory
                        .checked_handle()
                        .ok()
                        .flatten()
                        .ok_or_else(changed)
                };
                let _root = check()?;
                let (kind, stamp) = inspect(&file.path).map_err(|_| changed())?;
                if kind != FileType::RegularFile
                    || !file.path.starts_with(&directory.path)
                    || !stamp.real.starts_with(&directory.root)
                    || !directory.permits(&file.path, &stamp, kind)
                {
                    return Err(changed());
                }
                check()?;
                self.directory.remember_file(
                    file.id.clone(),
                    file.path.clone(),
                    stamp,
                    directory.scope.is_some(),
                );
            }
            self.file_page(&file.id, index, reveal)
        })
    }
}
