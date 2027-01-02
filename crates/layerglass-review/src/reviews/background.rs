//! Manages process cancellation tokens and the order of changes in each directory. Progress stays
//! in memory. The listener receives coalesced notifications on a separate thread.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{
    Arc, Condvar, Mutex, MutexGuard, PoisonError,
    mpsc::{self, SyncSender},
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use layerglass_core::{
    agents::{Answer, Progress, RunFailure},
    mask,
    model::{FailureReason, ToolId},
};

use super::{Reading, ReviewError, ReviewListener};
use crate::{
    model::{RunState, RunStep, SuggestionStatus},
    run::{Cancel, Job},
    store::Store,
};

const UPDATE_INTERVAL: Duration = Duration::from_millis(100);

/// Production uses the shared runner. Tests can generate progress and replies directly from the
/// instructions.
pub(super) type Runner =
    dyn Fn(&Job<'_>, &Cancel, &mut dyn FnMut(Progress)) -> Result<Answer, RunFailure> + Send + Sync;

/// Each task keeps a cancellation token while queued, running, or cleaning up processes. Windows
/// can query tasks without waiting for queue or disk operations.
#[derive(Clone, Default)]
struct Tasks(Arc<Mutex<HashMap<String, (ToolId, Cancel)>>>);

impl Tasks {
    /// Holds the lock briefly only when registering, canceling, removing, or querying tasks.
    fn lock(&self) -> MutexGuard<'_, HashMap<String, (ToolId, Cancel)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Checks for remaining tasks for the specified tool or for all tools if none is specified.
    fn busy(&self, tool: Option<ToolId>) -> bool {
        self.lock()
            .values()
            .any(|(id, _)| tool.is_none_or(|wanted| wanted == *id))
    }
}

/// The same lock protects task registration and the order in which tasks start.
#[derive(Default)]
pub(super) struct Jobs {
    queue: Vec<(String, Option<PathBuf>)>,
    running: HashSet<String>,
    tasks: Tasks,
    /// Suggestions for which the tool has exited but the final transaction hasn't committed yet.
    pub unfinished: HashSet<String>,
    pub closing: bool,
}

impl Jobs {
    /// The same tool can't accept another review until cancellation finishes.
    pub fn busy(&self, tool: ToolId) -> bool {
        self.tasks.busy(Some(tool))
    }

    /// Associates a review with the tool it uses.
    pub fn review(&mut self, id: &str, tool: ToolId) -> Cancel {
        self.queue.push((id.to_owned(), None));
        self.insert(id, tool)
    }

    /// Records queue order so execution doesn't depend on the operating system scheduling threads
    /// in the order they started.
    pub fn queue(&mut self, id: &str, tool: ToolId, folder: PathBuf) -> Cancel {
        self.queue.push((id.to_owned(), Some(folder)));
        self.insert(id, tool)
    }

    /// Registers a task that can be canceled.
    fn insert(&mut self, id: &str, tool: ToolId) -> Cancel {
        let cancel = Cancel::default();
        self.tasks
            .lock()
            .insert(id.to_owned(), (tool, cancel.clone()));
        cancel
    }

    /// Releases the old directory first and preserves the discussion's place in the queue when
    /// switching directories. A task queued slightly later may already be running in the new
    /// directory.
    pub fn redirect(&mut self, id: &str, folder: PathBuf) {
        self.running.remove(id);
        if let Some((_, current)) = self.queue.iter_mut().find(|(key, _)| key == id) {
            *current = Some(folder);
        }
    }

    /// Checks whether this task must wait for tasks queued earlier for the same directory or
    /// already running there.
    pub fn waiting(&self, id: &str) -> bool {
        let Some(index) = self.queue.iter().position(|(key, _)| key == id) else {
            return false;
        };
        let folder = &self.queue[index].1;
        self.queue.iter().enumerate().any(|(i, (key, other))| {
            other == folder && (i < index || (i > index && self.running.contains(key)))
        })
    }

    /// Checking queue order and claiming the directory require the same lock.
    pub fn begin(&mut self, id: &str) {
        self.running.insert(id.to_owned());
    }

    /// A discussion waits for all earlier tasks using the same tool and for earlier or running
    /// tasks in its directory, even if they use another tool.
    pub fn waiting_for_turn(&self, id: &str, tool: ToolId) -> bool {
        if self.waiting(id) {
            return true;
        }
        let tasks = self.tasks.lock();
        self.queue
            .iter()
            .take_while(|(key, _)| key != id)
            .any(|(key, _)| tasks.get(key).is_some_and(|(other, _)| *other == tool))
    }

    /// Releases the tool or directory when the task finishes.
    pub fn remove(&mut self, id: &str) {
        self.running.remove(id);
        self.tasks.lock().remove(id);
        self.queue.retain(|(key, _)| key != id);
    }

    /// Handles a cancellation request from the interface. The task keeps its place until the
    /// process exits.
    pub fn stop(&mut self, id: &str) {
        if let Some((_, task)) = self.tasks.lock().get(id) {
            task.cancel();
        }
    }

    /// Stops queued tasks as well when the interface closes.
    pub fn shutdown(&mut self) {
        self.closing = true;
        for (_, task) in self.tasks.lock().values() {
            task.cancel();
        }
    }
}

/// Worker threads share a database, queue, and notification channel.
pub(super) struct Background {
    pub store: Store,
    pub reading: Reading,
    pub run: Arc<Runner>,
    pub wake: Condvar,
    jobs: Mutex<Jobs>,
    tasks: Tasks,
    steps: Mutex<HashMap<String, RunStep>>,
    send: SyncSender<()>,
}

impl Background {
    /// Each app instance has its own set of tasks.
    pub fn new(store: Store, reading: Reading, run: Arc<Runner>, send: SyncSender<()>) -> Self {
        let jobs = Jobs::default();
        Self {
            store,
            reading,
            run,
            send,
            wake: Condvar::new(),
            tasks: jobs.tasks.clone(),
            jobs: Mutex::new(jobs),
            steps: Mutex::default(),
        }
    }

    /// The interface checks this when deciding whether it can quit or start another review.
    pub fn busy(&self, tool: Option<ToolId>) -> bool {
        self.tasks.busy(tool)
    }

    /// Locks the queue briefly and releases it before running the tool.
    pub fn active(&self) -> MutexGuard<'_, Jobs> {
        self.jobs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Uses the same queue lock to check and register new work. Once stopped, the backend rejects
    /// submissions even from windows that still hold a reference.
    pub fn accepting(&self) -> Result<MutexGuard<'_, Jobs>, ReviewError> {
        let jobs = self.active();
        if jobs.closing {
            Err(ReviewError::Unknown)
        } else {
            Ok(jobs)
        }
    }

    /// Commits any unfinished verification from the last run separately before accessing change
    /// records. The results survive even if the operation itself is rejected.
    pub fn changes(&self, id: &str) -> Result<MutexGuard<'_, Jobs>, ReviewError> {
        let mut live = self.accepting()?;
        if live.unfinished.contains(id) {
            self.store
                .write_changes(id, |_, tx| crate::change::recover(tx, id))?;
            self.notify();
            live.unfinished.remove(id);
        }
        Ok(live)
    }

    /// Coalesces pending notifications.
    pub fn notify(&self) {
        let _ = self.send.try_send(());
    }

    /// Progress has its own lock so windows can query it without waiting for queue operations,
    /// backups, or disk writes.
    pub fn steps(&self) -> MutexGuard<'_, HashMap<String, RunStep>> {
        self.steps.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Identifies and masks secrets in the original command before shortening the full home
    /// directory path to `~`.
    pub fn progress(&self, id: &str, step: &Progress) {
        let mut text = mask(&step.title);
        if let Some(home) = self.reading.roots.home.to_str()
            && !home.is_empty()
            && home != "/"
        {
            text = text.replace(&format!("{home}/"), "~/");
            if text.ends_with(home) {
                text.truncate(text.len() - home.len());
                text.push('~');
            }
        }
        let step = RunStep {
            kind: step.kind,
            title: text,
        };
        self.steps().insert(id.to_owned(), step);
        self.notify();
    }

    /// Marks the review as failed only if it's still running. The return value tells the stop
    /// request whether it still needs to cancel the tool.
    pub fn fail_review(&self, id: &str, error: &ReviewError) -> bool {
        self.store.show_failure(|book| {
            let Some(row) = book.runs.get_mut(id) else {
                return false;
            };
            if !matches!(row.run.state, RunState::Running { .. }) {
                return false;
            }
            Arc::make_mut(row).run.state = RunState::Failed {
                reason: FailureReason::Other,
                detail: error.detail(),
            };
            book.finish_review(id);
            true
        })
    }

    /// Keeps the suggestion and tells the window why the change failed to start or finish.
    pub fn fail_change(&self, id: &str, error: &ReviewError) {
        self.store.show_failure(|book| {
            if let Some(row) = book.entries.get_mut(id) {
                Arc::make_mut(row).suggestion.status = SuggestionStatus::Failed {
                    files: Vec::new(),
                    files_known: true,
                    reason: FailureReason::Other,
                    detail: error.detail(),
                };
            }
        });
    }
}

/// Allows only one listener. The callback runs without holding app locks so the window can fetch
/// the latest state directly.
pub(super) struct Notices {
    listener: Arc<Mutex<Option<Arc<dyn ReviewListener>>>>,
    thread: Option<JoinHandle<()>>,
}

impl Notices {
    /// A channel with capacity for one notification coalesces consecutive changes and ensures the
    /// final update gets through.
    pub fn new() -> Result<(Self, SyncSender<()>), ReviewError> {
        let (send, receive) = mpsc::sync_channel(1);
        let listener = Arc::new(Mutex::new(None::<Arc<dyn ReviewListener>>));
        let current = listener.clone();
        let thread = thread::Builder::new().spawn(move || {
            let mut next = Instant::now();
            while receive.recv().is_ok() {
                thread::sleep(next.saturating_duration_since(Instant::now()));
                let _ = receive.try_recv();
                let target = current
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone();
                if let Some(target) = target {
                    next = Instant::now() + UPDATE_INTERVAL;
                    target.changed();
                }
            }
        })?;
        Ok((
            Self {
                listener,
                thread: Some(thread),
            },
            send,
        ))
    }

    /// Replaces the listener for future notifications. A callback already selected may still run.
    pub fn listen(&self, listener: Arc<dyn ReviewListener>) {
        *self.listener.lock().unwrap_or_else(PoisonError::into_inner) = Some(listener);
    }
}

impl Drop for Notices {
    /// Once the worker threads and senders are gone, the receiving thread exits on its own. The
    /// callback itself may be releasing the last handle.
    fn drop(&mut self) {
        if let Some(thread) = self.thread.take()
            && thread.thread().id() != thread::current().id()
        {
            let _ = thread.join();
        }
    }
}
