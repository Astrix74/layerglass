//! Starts the user's tool for one task and reads its output line by line. The runner is independent
//! of individual tools. [`Agent::command`] supplies the arguments and output format.

#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

#[cfg(unix)]
mod command;
#[cfg(unix)]
mod environment;
#[cfg(unix)]
mod group;
#[cfg(unix)]
mod pipes;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use layerglass_core::agents::{Agent, Answer, Progress, RunFailure, Task};
use layerglass_core::model::FailureReason;

/// A token that can stop a run from another thread.
#[derive(Clone, Default)]
pub(crate) struct Cancel(Arc<AtomicBool>);

impl Cancel {
    /// Requests cancellation. If the tool has started, the runner attempts to stop its process
    /// group before returning.
    pub(crate) fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }

    /// Whether the caller has requested a stop.
    pub(crate) fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

/// A single run.
pub(crate) struct Job<'a> {
    pub(crate) agent: &'a Agent,
    pub(crate) task: Task<'a>,
    /// The instructions start with the marker. Review and discussion prompts end with the JSON
    /// Schema.
    pub(crate) prompt: &'a str,
    /// The JSON Schema the review reply must follow.
    pub(crate) schema: Option<&'a str>,
    pub(crate) limit: Duration,
}

/// Runs until exit, timeout, cancellation, or an error. Calls `progress` in order on the calling
/// thread and attempts to stop the process group and remove temporary files before returning.
pub(crate) fn run(
    job: &Job<'_>,
    cancel: &Cancel,
    progress: &mut dyn FnMut(Progress),
) -> Result<Answer, RunFailure> {
    #[cfg(unix)]
    {
        run_in(
            job,
            cancel,
            progress,
            environment::minimal(),
            Duration::from_secs(10),
        )
    }
    #[cfg(not(unix))]
    {
        let _ = (job, cancel, progress);
        Err(failure(FailureReason::Other, "process groups require Unix"))
    }
}

/// Loads a fresh login environment or falls back to a minimal one, then applies the tool's
/// environment settings.
#[cfg(unix)]
fn run_in(
    job: &Job<'_>,
    cancel: &Cancel,
    progress: &mut dyn FnMut(Progress),
    variables: environment::Variables,
    shell_limit: Duration,
) -> Result<Answer, RunFailure> {
    if cancel.is_cancelled() {
        return Err(failure(FailureReason::Cancelled, ""));
    }
    if job.limit.is_zero() {
        return Err(failure(FailureReason::TimedOut, ""));
    }
    let env = environment::load(variables, &job.agent.program, cancel, shell_limit)
        .map_err(io_failure)?;
    if cancel.is_cancelled() {
        return Err(failure(FailureReason::Cancelled, ""));
    }
    let mut files = command::Attachments::default();
    let result = files
        .prepare(job, env)
        .map_err(io_failure)
        .and_then(|mut command| group::execute(&mut command, job, cancel, progress));
    files.remove().map_err(io_failure)?;
    result
}

/// On failure, excludes lines containing the task marker and lines of at least 20 characters found
/// in the prompt before checking for connection errors.
#[cfg(unix)]
fn tool_failure(mut failure: RunFailure, errors: &str, prompt: &str) -> RunFailure {
    let diagnostic = |line: &str| {
        !line.contains(layerglass_core::agents::MARKER)
            && (line.chars().take(20).count() < 20 || !prompt.contains(line))
    };
    failure.detail = failure
        .detail
        .lines()
        .filter(|line| diagnostic(line))
        .collect::<Vec<_>>()
        .join("\n");
    if failure.reason != FailureReason::Other {
        return failure;
    }
    if connection_error(&failure.detail) {
        failure.reason = FailureReason::Offline;
    } else if let Some(line) = errors
        .lines()
        .rev()
        .find(|line| connection_error(line) && diagnostic(line))
    {
        // Some tools give the reason only on standard error. Keep that line without unrelated logs.
        failure.reason = FailureReason::Offline;
        if !failure.detail.is_empty() {
            failure.detail.push('\n');
        }
        failure.detail.push_str(line);
    }
    failure
}

/// Recognizes connection errors from the system and request libraries. Matches error codes as whole
/// words so parts of identifiers can't be mistaken for errors.
#[cfg(unix)]
fn connection_error(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .any(|word| {
            matches!(
                word,
                "enotfound"
                    | "eai_again"
                    | "enetunreach"
                    | "ehostunreach"
                    | "enetdown"
                    | "econnrefused"
                    | "econnreset"
                    | "failedtoopensocket"
                    | "err_proxy_tunnel"
            )
        })
        || [
            "network is unreachable",
            "network is down",
            "network error:",
            "could not resolve host",
            "dns error",
            "error sending request",
            "fetch failed",
            "unable to connect",
            "connection refused",
            "connection failed",
            "http2: client connection lost",
            "check the network connection.",
        ]
        .iter()
        .any(|phrase| text.contains(phrase))
}

/// Preserves the reason the tool or system gives so the caller can mask secrets consistently.
fn failure(reason: FailureReason, detail: impl ToString) -> RunFailure {
    RunFailure {
        reason,
        detail: detail.to_string(),
    }
}

/// File and pipe errors don't imply that the tool is missing.
#[cfg(unix)]
fn io_failure(error: std::io::Error) -> RunFailure {
    failure(FailureReason::Other, error)
}

#[cfg(all(test, unix))]
#[path = "../../tests/unit/run/mod.rs"]
pub(crate) mod tests;
