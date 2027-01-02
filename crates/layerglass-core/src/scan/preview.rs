//! Returns the first screenful of a large file when it opens. Registration already masked secrets
//! in this preview (`reading/first_screen.rs`). Rechecks read access and the version on disk before
//! returning it.

use super::Scan;
use crate::Error;

impl Scan {
    /// Opens the masked preview before all marks are ready. Only registered files whose identity
    /// and version still match can be read.
    pub fn file_preview(&self, id: &str) -> Result<Option<String>, Error> {
        self.checked_read(id, || {
            let entry = self
                .files
                .get(id)
                .ok_or_else(|| Error::UnknownFile(id.to_owned()))?;
            let (Some(content), Some(_), Some(_)) =
                (&entry.preview, &entry.stamp, entry.source.disk_path())
            else {
                return Ok(None);
            };
            if entry.credential {
                return Ok(None);
            }
            // Saving identical content in place changes only the timestamp, so the watcher keeps
            // the existing snapshot. Recheck identity, status, and revision as for a full read.
            if !entry.version_is_current(&entry.stamp, self.preferences.as_ref())
                && entry.read_current(self.preferences.as_ref()).is_none()
            {
                return Err(Error::FileChanged {
                    path: entry.source.display(&self.roots),
                });
            }
            Ok(Some(content.clone()))
        })
    }
}
