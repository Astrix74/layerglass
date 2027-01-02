//! A registered file's source, revision, and read status. `registration.rs` creates it when
//! registering the file. `Scan` uses it to reread the file and verify its revision when opening it
//! by ID.

use crate::Preferences;
use crate::format::json;
use crate::fs::paths;
use crate::model::{FileRole, FileState, Lang};
use crate::sources::resource::{ReadPolicy, Source};

/// The text, parse result, and masking ranges from this reread, always based on the same revision.
type Current = (
    text::Read,
    Option<Result<json::Node, json::Error>>,
    Vec<std::ops::Range<usize>>,
);
use crate::sources::{revision, text};

/// The source for one file ID. It stays on the Rust side, and the interface reads by ID.
#[derive(Clone)]
pub(crate) struct FileEntry {
    /// The scan checked the file's identity and may have inspected a prefix. Opening or searching
    /// reads the contents deferred by the scan budget or the resource preview limit.
    pub(crate) deferred: bool,
    /// The actual source and the policy for reading its contents. Each open reads from the source
    /// again.
    pub(crate) source: Source,
    pub(crate) lang: Lang,
    /// The file's role for the tool, such as a settings file or Codex configuration. The full file
    /// view uses it for line descriptions. Other files use `None`.
    pub(crate) role: Option<FileRole>,
    /// A preview prepared only for larger regular files on disk with complete masking context.
    pub(crate) preview: Option<String>,
    /// A file used by a command that generates credentials, such as a script specified in
    /// `apiKeyHelper` or a file it reads. Its text stays out of search because it may contain
    /// literal secrets in unrecognizable formats. The file displays as usual when the user
    /// explicitly opens it.
    pub(crate) credential: bool,
    pub(crate) state: FileState,
    pub(crate) revision: String,
    /// The object on disk actually read during registration.
    pub(crate) stamp: Option<text::FileStamp>,
}

impl FileEntry {
    /// Checks the target and file identity before returning a reread. Deferred files must match the
    /// saved stamp. Other files must match the recorded status and revision.
    pub(crate) fn read_current(&self, preferences: &dyn Preferences) -> Option<Current> {
        // Don't open a link's new target if it changed. The target may be outside the authorized
        // directory.
        if let (Some(stamp), Some(path)) = (&self.stamp, self.source.disk_path())
            && paths::follow(path).as_ref() != Some(&stamp.real)
        {
            return None;
        }
        let mut read = if self.state == FileState::PrivateText {
            text::private_metadata(self.source.disk_path()?)?
        } else {
            self.source.read(preferences)
        };
        let (parsed, secrets, _) = self.source.parse(&mut read);
        if self.deferred {
            // There is no full text to compare. Require the original stamp. For registered
            // resources, `Registered::read` also rechecks the target and hard link count.
            return (self.stamp.is_some() && read.stamp == self.stamp)
                .then_some((read, parsed, secrets));
        }
        let same_object = match (&self.stamp, &read.stamp) {
            (Some(seen), Some(now)) => seen.same_object(now),
            (None, None) => true,
            _ => false,
        };
        (same_object && read.state == self.state && revision(&read) == self.revision)
            .then_some((read, parsed, secrets))
    }

    /// Checks the disk revision on a cache hit to determine whether the cached text is still
    /// usable. System preferences have no file, so it checks their contents.
    pub(crate) fn version_is_current(
        &self,
        stamp: &Option<text::FileStamp>,
        preferences: &dyn Preferences,
    ) -> bool {
        if let Source::Disk {
            policy: ReadPolicy::Registered(_, reg),
            ..
        } = &self.source
        {
            return reg
                .as_ref()
                .is_some_and(|reg| stamp.as_ref() == Some(&reg.stamp) && reg.current());
        }
        match stamp {
            Some(stamp) => self
                .source
                .disk_path()
                .is_some_and(|path| stamp.is_current(path)),
            None => self.read_current(preferences).is_some(),
        }
    }
}
