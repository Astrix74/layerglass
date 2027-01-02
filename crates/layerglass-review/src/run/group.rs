//! Monitors the process group for one run. Cleans up processes working on behalf of the main
//! program even if it exits first.

use std::io;
use std::process::{Child, Command, ExitStatus};
use std::thread;
use std::time::{Duration, Instant};

use layerglass_core::agents::{Answer, Progress, RunFailure};
use layerglass_core::model::FailureReason;
use rustix::io::Errno;
use rustix::process::{Pid, Signal, kill_process_group, test_kill_process_group};

use super::pipes::Pipes;
use super::{Cancel, Job, failure, io_failure};

const POLL: Duration = Duration::from_millis(10);
const GRACE: Duration = Duration::from_secs(2);

/// Holds the leader's handle through process group cleanup and exit status collection.
pub(super) struct Group {
    pub(super) child: Child,
    finished: bool,
}

/// Creates a separate process group directly and delivers progress updates in order on the original
/// thread.
pub(super) fn execute(
    command: &mut Command,
    job: &Job<'_>,
    cancel: &Cancel,
    progress: &mut dyn FnMut(Progress),
) -> Result<Answer, RunFailure> {
    let start = Instant::now();
    if cancel.is_cancelled() {
        return Err(failure(FailureReason::Cancelled, ""));
    }
    let mut group = Group::spawn(command).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            failure(FailureReason::NotFound, error)
        } else {
            io_failure(error)
        }
    })?;
    let prompt = job.agent.command.encode_prompt(job.prompt);
    let mut pipes = Pipes::open(&group.child, job, prompt.as_bytes()).map_err(io_failure)?;
    let mut stopped = None;
    loop {
        if cancel.is_cancelled() {
            stopped = Some(FailureReason::Cancelled);
            break;
        }
        if start.elapsed() >= job.limit {
            stopped = Some(FailureReason::TimedOut);
            break;
        }
        if group.child.try_wait().map_err(io_failure)?.is_some() {
            break;
        }
        if !pipes.transfer(&mut group.child, progress)? {
            thread::sleep(POLL);
        }
    }
    let status = group.stop().map_err(io_failure)?;
    // The pipes may still contain recently reported file paths at exit. Deliver the remaining
    // progress updates even on cancellation.
    while pipes.transfer(&mut group.child, progress)? {}
    let answer = pipes.finish(status.code(), job.prompt, progress);
    if let Some(reason) = stopped {
        return Err(failure(reason, ""));
    }
    answer
}

impl Group {
    /// The tool and the login shell each have their own process group.
    pub(super) fn spawn(command: &mut Command) -> io::Result<Self> {
        use std::os::unix::process::CommandExt;
        Ok(Self {
            child: command.process_group(0).spawn()?,
            finished: false,
        })
    }

    /// Signals the whole group to exit and gives the tool two seconds to finish. Checks the
    /// remaining members even if the leader exits first.
    pub(super) fn stop(&mut self) -> io::Result<ExitStatus> {
        self.child.stdin.take();
        let group = Pid::from_child(&self.child);
        let deadline = Instant::now() + GRACE;
        if signal(group, Signal::TERM)? {
            let mut killed = false;
            loop {
                let _exited = self.child.try_wait()?.is_some();
                match test_kill_process_group(group) {
                    Err(Errno::SRCH) => break,
                    // macOS returns `EPERM` when no process in the group can receive a signal,
                    // usually because the processes have exited and await reaping. Once the leader
                    // has exited and the deadline has passed, stop waiting. We lack permission to
                    // terminate any members still running. The leader may have exited since the
                    // check above, so check again even after the deadline.
                    #[cfg(target_os = "macos")]
                    Err(Errno::PERM) if _exited && Instant::now() >= deadline => break,
                    #[cfg(target_os = "macos")]
                    Err(Errno::PERM) if Instant::now() < deadline + GRACE => thread::sleep(POLL),
                    Err(error) => return Err(error.into()),
                    Ok(()) if !killed && Instant::now() >= deadline => {
                        killed = true;
                        if !signal(group, Signal::KILL)? {
                            break;
                        }
                    }
                    Ok(()) if Instant::now() >= deadline + GRACE => {
                        return Err(io::Error::other(
                            "process group still present after SIGKILL",
                        ));
                    }
                    Ok(()) => thread::sleep(POLL),
                }
            }
        }
        let status = self.child.wait()?;
        self.finished = true;
        Ok(status)
    }
}

impl Drop for Group {
    /// Ensures no tool stays running in the background if a read or write fails or a callback
    /// unwinds the stack.
    fn drop(&mut self) {
        if !self.finished && self.stop().is_err() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

/// The last process may exit between the check and the signal.
fn signal(group: Pid, how: Signal) -> io::Result<bool> {
    match kill_process_group(group, how) {
        Ok(()) => Ok(true),
        Err(Errno::SRCH) => Ok(false),
        #[cfg(target_os = "macos")]
        Err(Errno::PERM) => Ok(true),
        Err(error) => Err(error.into()),
    }
}

#[cfg(all(test, target_os = "macos"))]
#[path = "../../tests/unit/group.rs"]
mod tests;
