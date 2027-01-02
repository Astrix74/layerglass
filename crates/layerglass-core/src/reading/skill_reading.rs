//! Reads a skill's contents and directory preview. Rolls back everything registered by this read if
//! the directory changes midway.
use super::{Builder, OpenedRoot};
use std::path::Path;

/// Resource previews only append files and usage records. Saving their starting positions lets the
/// reader roll back just this read if the directory becomes invalid.
pub(crate) struct SkillStart {
    /// The number of files registered before the preview, including files still in use by other
    /// tools and projects.
    files: usize,
    /// All kind associations recorded before this entry point must be preserved.
    touches: usize,
    /// The resource root ID and whether this read registered it. Other projects may already use the
    /// same root, so only a newly registered root can be removed.
    root: Option<(String, bool)>,
}

impl Builder<'_> {
    /// Starts collecting the contents and preview without copying the existing source table or
    /// text.
    pub(crate) fn begin_skill(&self, root: Option<&OpenedRoot>) -> SkillStart {
        SkillStart {
            files: self.metas.len(),
            touches: self.touched.len(),
            root: root.map(|dir| (dir.id.clone(), dir.added)),
        }
    }

    /// Discards unverified sources, parse results, and usage records when the directory changes
    /// during the read. Keeps only evidence that the directory couldn't be checked.
    pub(crate) fn discard_skill(&mut self, start: SkillStart, dir: &Path) {
        self.skill_changed = true;
        self.touched.truncate(start.touches);
        for file in self.metas.drain(start.files..) {
            self.entries.remove(&file.id);
            self.loaded.remove(&file.id);
        }
        if let Some((id, added)) = start.root {
            // The listing may contain files just removed from the registry. Enumerate it again next
            // time.
            self.previews.remove(&id);
            if added {
                self.directory.discard_root(&id);
            }
        }
        self.unchecked_directory(dir);
    }
}
