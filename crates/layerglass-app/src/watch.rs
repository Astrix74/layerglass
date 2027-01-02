//! Coalesces system events registered by the last scan into one refresh. Windows that share a
//! reading also share its watchers. For a single file, the core decides whether a partial read is
//! possible. Changes to watch coverage, lost events, and a return to the foreground require a full
//! check. Each window receives a notification only if its own report actually changed.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use layerglass_core::{Scan, WatchPath, change_matters};
use notify::event::{CreateKind, MetadataKind, ModifyKind};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::Core;
use crate::reading::Reading;

#[cfg(target_os = "macos")]
mod vnode;

/// Coalesces bursts of events from one save. Shortens only the initial idle wait. The minimum
/// interval and maximum wait still govern refreshes during continuous writes.
const QUIET: Duration = Duration::from_millis(24);
/// The longest wait before reading when events keep arriving.
const LONGEST_WAIT: Duration = Duration::from_millis(300);
/// The minimum interval between reads because tools may rewrite their files continuously.
const LEAST_GAP: Duration = Duration::from_millis(150);

/// A listener implemented in Swift. When something previously read changes, the API rereads it and
/// calls the listener if the report differs from the last one delivered to Swift. The callback runs
/// on the API's background thread, so Swift switches back to the main thread itself.
#[uniffi::export(with_foreign)]
pub trait ChangeListener: Send + Sync {
    /// Signals a report change without sending content. Swift calls `update` for the new report and
    /// the changes to show on screen.
    fn changed(&self);
}

/// The result of starting a file watcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum WatchStart {
    /// This window started watching first. The UI checks again to catch changes that happened
    /// before watching began.
    Started,
    /// The window joined an existing watcher or its listener registration was ignored.
    Joined,
    /// The system won't allow file watching. The UI still rereads files when it returns to the
    /// foreground.
    Unavailable,
}

/// The state used to watch files.
pub(crate) struct Watching {
    /// The system file watcher, or `None` if the system disallows watching. The UI still rereads
    /// files when it returns to the foreground.
    watcher: Option<RecommendedWatcher>,
    /// Adds kernel object notifications for configuration files already read because macOS may
    /// delay directory events after idle periods.
    #[cfg(target_os = "macos")]
    direct: Option<vnode::DirectWatch>,
    /// The paths being watched. System events arrive on another thread that checks these paths to
    /// decide which changes matter, so the list has its own shared lock.
    watched: Arc<Mutex<Vec<WatchPath>>>,
    /// Separates notifications from reads so the system dispatch thread never waits for a scan to
    /// finish.
    again: Requests,
    /// Whether the system accepted the most recent watch registration.
    registered: bool,
}

impl Watching {
    /// Returns whether the system is reporting file changes.
    fn is_available(&self) -> bool {
        self.watcher.is_some() && self.registered
    }
}

/// Allows a partial refresh only while successive writes target the same path. A second path
/// triggers a full scan.
#[derive(Debug, PartialEq, Eq)]
enum Refresh {
    /// The structure is unknown or configuration must be rediscovered.
    All,
    /// One path may qualify for a partial refresh. The core checks the file before reusing data.
    File(PathBuf),
}

/// Uses the queue only to wake the task. Pending work stores at most one path.
#[derive(Clone)]
struct Requests {
    /// A single-slot wakeup queue that closes automatically when the consumer exits.
    wake: SyncSender<()>,
    /// Always merges the latest change, even when the queue is full.
    pending: Arc<Mutex<Option<Refresh>>>,
}

impl Requests {
    /// Merges requests before sending so structural changes and lost-event signals still take
    /// effect when the wakeup queue is full.
    fn push(&self, request: Refresh) {
        let mut pending = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
        *pending = Some(match pending.as_ref() {
            Some(previous) if *previous != request => Refresh::All,
            _ => request,
        });
        let _ = self.wake.try_send(());
    }
}

/// Ignores reads and access time changes alone. Permission changes, ownership changes, renames, and
/// changes with no identifiable location require a full check.
fn request_for(event: notify::Result<Event>, watched: &[WatchPath]) -> Option<Refresh> {
    let Ok(mut event) = event else {
        return Some(Refresh::All);
    };
    if event.need_rescan() {
        return Some(Refresh::All);
    }
    if matches!(
        event.kind,
        EventKind::Access(_) | EventKind::Modify(ModifyKind::Metadata(MetadataKind::AccessTime))
    ) {
        return None;
    }
    if event.paths.is_empty() {
        return Some(Refresh::All);
    }
    if !event.paths.iter().any(|path| change_matters(watched, path)) {
        return None;
    }
    // FSEvents can report Create(File), metadata, and Data together for one in-place save. Merge
    // events for the same path. The core checks the open descriptor to confirm it's still the
    // original file.
    if event.paths.len() == 1
        && matches!(
            event.kind,
            EventKind::Create(CreateKind::File)
                | EventKind::Modify(
                    ModifyKind::Data(_)
                        | ModifyKind::Any
                        | ModifyKind::Metadata(
                            MetadataKind::Any | MetadataKind::Extended | MetadataKind::WriteTime
                        )
                )
        )
    {
        return event.paths.pop().map(Refresh::File);
    }
    Some(Refresh::All)
}

/// Waits on a background thread for events to settle after a wakeup, then rereads and notifies
/// windows whose reports changed. `reading` doesn't keep the reading alive. When the last window
/// releases it, the wakeup channel closes and the thread exits.
fn read_when_asked(
    reading: &Weak<Reading>,
    asked: &Receiver<()>,
    pending: &Mutex<Option<Refresh>>,
) {
    let mut last_read: Option<Instant> = None;
    while asked.recv().is_ok() {
        let first = Instant::now();
        // Keep merging during the rate limit delay so writes already consumed during the wait don't
        // carry over to the next round.
        let earliest = last_read.map_or(first, |last| last + LEAST_GAP);
        let deadline = first + LONGEST_WAIT;
        loop {
            let until = (Instant::now() + QUIET).max(earliest).min(deadline);
            let now = Instant::now();
            if now >= until {
                break;
            }
            match asked.recv_timeout(until - now) {
                Ok(()) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => break,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
        let Some(request) = pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        else {
            continue;
        };
        last_read = Some(Instant::now());
        let Some(reading) = reading.upgrade() else {
            break;
        };
        // If no window has received a report yet, there's nothing to compare. The windows will
        // request their own reports shortly.
        if !reading
            .windows()
            .iter()
            .any(|window| window.handed().is_some())
        {
            continue;
        }
        let read = match request {
            Refresh::All => reading.read(None, |_| {}),
            Refresh::File(path) => reading.read(Some(&path), |_| {}),
        };
        // No windows still use this reading.
        if read.is_err() {
            return;
        }
        reading.tell_windows(None);
    }
}

/// Evaluates each system event against only the latest registered paths. The system callback holds
/// neither a core nor a snapshot.
fn system_watcher(
    again: &Requests,
    watched: &Arc<Mutex<Vec<WatchPath>>>,
) -> Option<RecommendedWatcher> {
    let again = again.clone();
    let watched = Arc::clone(watched);
    notify::recommended_watcher(move |event: notify::Result<Event>| {
        let request = request_for(
            event,
            &watched.lock().unwrap_or_else(PoisonError::into_inner),
        );
        if let Some(request) = request {
            again.push(request);
        }
    })
    .ok()
}

#[uniffi::export]
impl Core {
    /// Immediately invalidates this window's authorization and queued requests. Only the first call
    /// takes effect. Even a progress callback can call it without waiting for the read.
    pub fn retire(&self) {
        // Once this window becomes inactive, another window sharing the reading can install its own
        // temporary project in place. Deactivate the window and take its temporary project under
        // one lock so we can't take the other window's project.
        let current = self.reading.lock().unwrap_or_else(PoisonError::into_inner);
        let mut choice = current.choice();
        if self.window.retired.swap(true, Ordering::AcqRel) {
            return;
        }
        let selected = choice.preview.take();
        drop(choice);
        drop(current);
        if let Some(selected) = selected {
            selected.revoke();
        }
    }

    /// Deactivates this window. If it's the last window using this reading, removes the watcher and
    /// waits outside the lock for the system to release it. Repeated calls don't restart the
    /// watcher.
    pub fn finish_watching(&self) {
        self.retire();
        self.window.stop_listening();
        // Use the same lock as admission so no window can join after the watcher is removed.
        let readings = self.machine.readings();
        let watching = self.reading().remove_window(&self.window);
        drop(readings);
        drop(watching);
    }

    /// Starts watching files. When something previously read changes on disk, rereads it and calls
    /// `listener.changed()` if the report differs from the last one delivered to Swift. Subsequent
    /// calls do nothing. Returns `Unavailable` if the system disallows watching. The UI can still
    /// refresh by calling `look_again` when it returns to the foreground. Swift calls this off the
    /// main thread because it starts the system file watcher. The core retains `listener`, so a
    /// strong reference back to the core would prevent both from being released. In Swift,
    /// `listener` holds only a weak reference to the core or its owner.
    pub fn watch(&self, listener: Arc<dyn ChangeListener>) -> WatchStart {
        if !self.window.listen(listener) {
            return WatchStart::Joined;
        }
        let reading = self.reading();
        let start = reading.start_watching();
        // Another window may have installed a new scan for this reading before registration.
        if let Some(scan) = reading.latest() {
            self.window.tell_if_changed(&scan);
        }
        start
    }

    /// Schedules a reread after a short delay as if a file had changed. Sends the usual
    /// notification if the report differs from the last one delivered to Swift. The UI calls this
    /// when it returns to the foreground. Does nothing until a window starts watching this reading.
    pub fn look_again(&self) {
        if self.window.is_retired() {
            return;
        }
        let reading = self.reading();
        let watching = reading
            .watching
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(watching) = watching.as_ref() {
            watching.again.push(Refresh::All);
        }
    }
}

impl Reading {
    /// Creates the watcher and starts waiting for events. Leaves an existing watcher unchanged.
    pub(crate) fn start_watching(self: &Arc<Self>) -> WatchStart {
        let mut watching = self.watching.lock().unwrap_or_else(PoisonError::into_inner);
        if !self.is_wanted() {
            return WatchStart::Unavailable;
        }
        if let Some(watching) = watching.as_ref() {
            return if watching.is_available() {
                WatchStart::Joined
            } else {
                WatchStart::Unavailable
            };
        }
        let (wake, asked) = sync_channel(1);
        let pending = Arc::new(Mutex::new(None));
        let again = Requests {
            wake,
            pending: Arc::clone(&pending),
        };
        let watched = Arc::new(Mutex::new(Vec::<WatchPath>::new()));
        let watcher = system_watcher(&again, &watched);
        *watching = Some(Watching {
            watcher,
            #[cfg(target_os = "macos")]
            direct: None,
            watched,
            again,
            registered: true,
        });
        drop(watching);
        let reading = Arc::downgrade(self);
        std::thread::spawn(move || read_when_asked(&reading, &asked, &pending));
        // A progress callback can start watching, so don't try to acquire the read turn again.
        // Check for the latest scan under the watcher lock during registration.
        if let Some(scan) = self.latest() {
            self.follow(&scan);
        }
        if self.is_followed() {
            WatchStart::Started
        } else {
            WatchStart::Unavailable
        }
    }

    /// Checks whether the latest scan will track file changes. Counts a just-finished scan before
    /// the window has started watching, but excludes cases where the system disallows watching.
    pub(crate) fn is_followed(&self) -> bool {
        self.watching
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_none_or(Watching::is_available)
    }

    /// Updates watches for the latest scan, including replaced files and failed registrations.
    /// After moving the watches, requests a reread to catch changes during the gap. Does nothing
    /// until a window calls `watch`.
    pub(crate) fn follow(&self, scan: &Scan) {
        if !self.is_wanted() {
            return;
        }
        let _scope = self.machine.read_scope();
        let mut watching = self.watching.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(watching) = watching.as_mut() else {
            return;
        };
        if !self
            .latest()
            .is_some_and(|latest| std::ptr::eq(scan, latest.as_ref()))
        {
            return;
        }
        // An atomic replacement can leave the paths unchanged while invalidating a previously
        // registered file. Check identity before comparing paths.
        #[cfg(target_os = "macos")]
        vnode::DirectWatch::follow(&mut watching.direct, scan, &watching.again);
        watching.follow(scan.watch_paths());
    }
}

impl Watching {
    /// Adds and removes system watches to match the paths from this scan.
    fn follow(&mut self, wanted: Vec<WatchPath>) {
        // Copy the list and release the lock immediately. Moving watches waits for the system event
        // thread, which needs this lock.
        let was = self
            .watched
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let was_available = self.is_available();
        if was == wanted && was_available {
            return;
        }
        // After a failed registration, the system may have accepted only some paths. Rebuild the
        // watcher to establish actual coverage. Use a new stream after access is revoked too,
        // because macOS resolves links again when removing old paths.
        let was = if !was_available
            || (cfg!(target_os = "macos")
                && was.iter().any(|old| wanted.binary_search(old).is_err()))
        {
            self.watcher = None;
            self.watcher = system_watcher(&self.again, &self.watched);
            Vec::new()
        } else {
            was
        };
        self.registered = self.watcher.as_mut().is_some_and(|watcher| {
            let mut paths = watcher.paths_mut();
            let mut accepted = true;
            #[cfg(not(target_os = "macos"))]
            for old in was.iter().filter(|w| wanted.binary_search(w).is_err()) {
                accepted &= paths.remove(&old.path).is_ok();
            }
            for new in wanted.iter().filter(|w| was.binary_search(w).is_err()) {
                let mode = if new.tree {
                    RecursiveMode::Recursive
                } else {
                    RecursiveMode::NonRecursive
                };
                accepted &= paths.add(&new.path, mode).is_ok();
            }
            paths.commit().is_ok() && accepted
        });
        *self.watched.lock().unwrap_or_else(PoisonError::into_inner) = wanted;
        // A directory may have been deleted just after the scan. Read again after moving the
        // watcher or losing it for the first time. After repeated failures, wait for an external
        // refresh.
        if self.registered || was_available {
            self.again.push(Refresh::All);
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/watch.rs"]
mod tests;
