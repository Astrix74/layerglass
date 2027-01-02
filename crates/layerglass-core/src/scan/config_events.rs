//! Selects the handles the macOS app layer uses for notifications about the current configuration.
//! Accepts only configurations actually read in this scan and gives the window no path parameter.
use super::Scan;
use crate::model::{FileRole, FileState};
use crate::sources::text::FileStamp;
use kqueue::{EventData, EventFilter, FilterFlag, Watcher};
use rustix::fs::{Mode, OFlags};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, PipeReader},
    os::fd::{AsRawFd, OwnedFd},
    path::Path,
};

/// Directory events still cover all sources. Cap additional file watches so project and skill
/// counts don't determine how many handles stay open. Primary configuration files take priority.
const MAX_DIRECT_FILES: usize = 32;
/// O_EVTONLY from the Darwin SDK's sys/fcntl.h requests only kernel events. O_NOFOLLOW_ANY prevents
/// following redirected links anywhere along the path.
const EVENTS_ONLY: OFlags = OFlags::from_bits_retain(0x0000_8000);
/// Forbids symbolic links anywhere in the resolved path, including parent directories replaced by
/// links.
const NO_LINKS: OFlags = OFlags::from_bits_retain(0x2000_0000);

/// Borrows only registered local configurations. Comparing identities opens no new handles. Event
/// subscriptions start only when switching queues.
#[derive(Default)]
pub struct ConfigurationEvents<'scan> {
    /// Subscribes once per device and file number pair. The original path detects retargeted links
    /// and the resolved path allows opening the file without following links.
    files: BTreeMap<(u64, u64), (&'scan Path, &'scan FileStamp)>,
    /// A file changed after the scan and before handoff. A reread is needed even if no files
    /// qualify for subscriptions this time.
    changed: bool,
}

impl ConfigurationEvents<'_> {
    /// Rechecks the original paths after kevent registration to cover the gap between reading and
    /// watching. If the system disallows queue creation and file versions haven't changed, relies
    /// on directory events without repeatedly requesting rereads.
    pub fn changed(&self) -> bool {
        self.changed
            || self
                .files
                .values()
                .any(|(path, stamp)| !stamp.is_current(path))
    }

    /// Returns device and file numbers in stable order to determine whether the watches need
    /// rebuilding.
    pub fn identities(&self) -> impl Iterator<Item = (u64, u64)> + '_ {
        self.files.keys().copied()
    }

    /// Registers write, replacement, and permission notifications for each object with kevent(2).
    /// Only the app layer's dedicated thread blocks on the iterator. Closing the pipe's write end
    /// stops the wait. An error notification requests one full reread and ends the subscription to
    /// prevent an error loop.
    pub fn subscribe(
        &self,
        cancel: PipeReader,
    ) -> io::Result<impl Iterator<Item = ()> + Send + use<>> {
        // On Darwin, `read` can still succeed with `O_EVTONLY`. Only the iterator owns the handles.
        // Never pass them to the window or borrow the snapshot across threads.
        let files = self
            .files
            .values()
            .map(|(path, stamp)| event_handle(path, stamp))
            .collect::<io::Result<Vec<_>>>()?;
        let mut queue = Watcher::new()?;
        queue.add_fd(
            cancel.as_raw_fd(),
            EventFilter::EVFILT_READ,
            FilterFlag::empty(),
        )?;
        let flags = FilterFlag::NOTE_WRITE
            | FilterFlag::NOTE_ATTRIB
            | FilterFlag::NOTE_DELETE
            | FilterFlag::NOTE_RENAME
            | FilterFlag::NOTE_REVOKE
            | FilterFlag::NOTE_LINK;
        for file in &files {
            queue.add_fd(file.as_raw_fd(), EventFilter::EVFILT_VNODE, flags)?;
        }
        queue.watch()?;

        let mut finished = false;
        Ok(std::iter::from_fn(move || {
            // The queue borrows descriptor numbers. All handles are released with the iterator, and
            // the app receives no readable files.
            let _held = (&cancel, &files);
            while !finished {
                match queue.poll_forever(None)?.data {
                    EventData::ReadReady(_) => break,
                    EventData::Error(error) if error.kind() == io::ErrorKind::Interrupted => {
                        continue;
                    }
                    EventData::Vnode(_) => return Some(()),
                    _ => {
                        finished = true;
                        return Some(());
                    }
                }
            }
            None
        })
        .fuse())
    }
}

impl Scan {
    /// Adds watches only for local settings independent of temporary access grants. Directory
    /// watches that follow current grants still cover project sources. This handoff stays within
    /// Rust and isn't exposed through UniFFI. Existing directory watches cover files beyond the
    /// budget, permission changes, and registration failures.
    pub fn configuration_events(&self) -> ConfigurationEvents<'_> {
        if !self.access_current() {
            return ConfigurationEvents::default();
        }
        let mut selected: Vec<_> = self
            .files
            .values()
            .filter_map(|entry| {
                if entry.credential || entry.state != FileState::Text {
                    return None;
                }
                // Use an exhaustive allow list. Each new source needs a defined authorization
                // lifetime first. AGENTS.md can be local to this Mac or part of a project.
                let primary = match entry.role? {
                    FileRole::UserSettings | FileRole::CodexConfig | FileRole::GlobalConfig => true,
                    FileRole::ManagedSettings
                    | FileRole::Keybindings
                    | FileRole::CodexProfile
                    | FileRole::CodexSystemConfig
                    | FileRole::CodexManagedConfig
                    | FileRole::CodexRequirements => false,
                    FileRole::ProjectSettings
                    | FileRole::LocalSettings
                    | FileRole::CodexProjectConfig
                    | FileRole::CodexInstructions => return None,
                };
                Some((!primary, entry.source.disk_path()?, entry.stamp.as_ref()?))
            })
            .collect();
        // Register primary files affecting all projects first. Random hash table order mustn't
        // affect results with equal priority.
        selected.sort_unstable_by_key(|(secondary, path, _)| (*secondary, *path));
        let mut sources = ConfigurationEvents::default();
        for (_, path, stamp) in selected {
            if sources.files.len() == MAX_DIRECT_FILES {
                break;
            }
            if !crate::fs::read_scope::allows(&stamp.real) {
                continue;
            }
            if stamp.is_current(path) {
                sources
                    .files
                    .entry(stamp.identity())
                    .or_insert((path, stamp));
            } else {
                sources.changed = true;
            }
        }
        if self.access_current() {
            sources
        } else {
            ConfigurationEvents::default()
        }
    }
}

/// Rechecks the active volume and original path. After opening the file, verifies its identity
/// through the handle. On failure, directory watches and the version check after registration take
/// over.
fn event_handle(path: &Path, stamp: &FileStamp) -> io::Result<OwnedFd> {
    if !crate::fs::read_scope::allows(&stamp.real) || !stamp.is_current(path) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let flags = EVENTS_ONLY | NO_LINKS | OFlags::CLOEXEC | OFlags::NONBLOCK;
    let file = File::from(rustix::fs::open(&stamp.real, flags, Mode::empty())?);
    let current = FileStamp::from_file(stamp.real.clone(), &file)?;
    if current != *stamp {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(file.into())
}
