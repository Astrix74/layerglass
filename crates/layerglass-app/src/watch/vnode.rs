//! Supplements configuration notifications that FSEvents may delay after idle periods.
//! Reading::follow supplies verified objects. Events only wake the existing reread queue. FSEvents
//! still handles directory additions and removals, changes to link targets, unregistered objects,
//! and recovery from failures.
use super::{Refresh, Requests};
use layerglass_core::{ConfigurationEvents, Scan};
use std::io::{self, PipeWriter};
use std::thread::{self, JoinHandle};

/// The device and file numbers together identify an open object. A new file with the same name
/// can't reuse that identity while the old handle is alive.
type Identity = (u64, u64);

/// Each reading has at most one set of watches. Closing the write end immediately wakes the blocked
/// event thread without periodic polling.
pub(super) struct DirectWatch {
    /// Matches the current watch set by file identity alone. Holds no paths, reports, or temporary
    /// project access grants.
    identities: Vec<Identity>,
    /// Used only to stop watching. Never sends file data.
    stop: Option<PipeWriter>,
    /// Waits for all old handles to be released when the preview ends so no watch on a temporary
    /// directory stays active in the background.
    worker: Option<JoinHandle<()>>,
}

impl DirectWatch {
    /// Reuses the existing thread for ordinary rereads. On atomic replacement, registers the new
    /// object before releasing the old one. Keeps only directory watches on failure.
    pub(super) fn follow(current: &mut Option<Self>, scan: &Scan, requests: &Requests) {
        let files = scan.configuration_events();
        let identities: Vec<_> = files.identities().collect();
        let active = current.as_ref().is_some_and(|watch| {
            watch.identities == identities
                && watch
                    .worker
                    .as_ref()
                    .is_some_and(|thread| !thread.is_finished())
        });
        if !active {
            *current = if identities.is_empty() {
                None
            } else {
                Self::start(&files, identities, requests.clone()).ok()
            };
        }
        // Comparing paths can't detect successive atomic replacements. Let the existing queue merge
        // version changes across registration so persistent failures don't cause a busy loop.
        if files.changed() {
            requests.push(Refresh::All);
        }
    }

    /// Uses Darwin kevent(2) with EVFILT_VNODE to report writes, replacements, and access status
    /// changes on open objects. Completes registration synchronously before returning so thread
    /// scheduling doesn't widen the gap between scanning and watching.
    fn start(
        files: &ConfigurationEvents<'_>,
        identities: Vec<Identity>,
        requests: Requests,
    ) -> io::Result<Self> {
        let (cancel, stop) = io::pipe()?;
        let events = files.subscribe(cancel)?;
        let worker = thread::Builder::new()
            .name("layerglass-config-events".into())
            .spawn(move || {
                // Settings affect permissions and multiple kinds. Even a single notification
                // requires a full reread under the existing rules.
                for () in events {
                    requests.push(Refresh::All);
                }
            })?;
        Ok(Self {
            identities,
            stop: Some(stop),
            worker: Some(worker),
        })
    }
}

impl Drop for DirectWatch {
    /// Stops without waiting for another disk write. The event thread touches only the pending
    /// queue and never waits for the core's scan lock.
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/watch/vnode.rs"]
mod tests;
