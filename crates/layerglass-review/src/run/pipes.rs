//! Alternates pipe reads and writes on the calling thread. Each pass transfers at most one chunk
//! per pipe so neither side blocks the other or delays cancellation checks.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::process::Child;

use layerglass_core::agents::{Answer, OutputReader, Progress, RunFailure};
use layerglass_core::model::FailureReason;
use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};

use super::{Job, failure, io_failure};

const MAX_LINE: usize = 64 * 1024 * 1024;
const ERROR_TAIL: usize = 64 * 1024;
const CHUNK: usize = 32 * 1024;

/// I/O state for one run. Borrows the instructions only until the write finishes and keeps only the
/// current line of standard output.
pub(super) struct Pipes<'a> {
    pending: &'a [u8],
    line: Vec<u8>,
    errors: VecDeque<u8>,
    reader: Box<dyn OutputReader>,
}

impl<'a> Pipes<'a> {
    /// Makes only the parent's ends of the pipes nonblocking so the tool can still wait for input
    /// as usual.
    pub(super) fn open(child: &Child, job: &Job<'_>, pending: &'a [u8]) -> io::Result<Self> {
        use std::os::fd::AsFd;
        for fd in [
            child.stdin.as_ref().map(AsFd::as_fd),
            child.stdout.as_ref().map(AsFd::as_fd),
            child.stderr.as_ref().map(AsFd::as_fd),
        ]
        .into_iter()
        .flatten()
        {
            fcntl_setfl(fd, fcntl_getfl(fd)? | OFlags::NONBLOCK)?;
        }
        Ok(Self {
            pending,
            line: Vec::new(),
            errors: VecDeque::with_capacity(ERROR_TAIL),
            reader: job.agent.command.reader(job.task.kind),
        })
    }

    /// Reads both output streams and tries to write another chunk of instructions. The caller can
    /// continue immediately if any data moved.
    pub(super) fn transfer(
        &mut self,
        child: &mut Child,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<bool, RunFailure> {
        let mut buffer = [0; CHUNK];
        let out = read(&mut child.stdout, &mut buffer).map_err(io_failure)?;
        for part in buffer[..out].split_inclusive(|byte| *byte == b'\n') {
            let line = part.strip_suffix(b"\n");
            let bytes = line.unwrap_or(part);
            if self.line.len() + bytes.len() > MAX_LINE {
                return Err(failure(
                    FailureReason::Unreadable,
                    "output line exceeds 64 MiB",
                ));
            }
            self.line.extend_from_slice(bytes);
            if line.is_some() {
                self.emit(progress)?;
            }
        }
        let err = read(&mut child.stderr, &mut buffer).map_err(io_failure)?;
        let discard = (self.errors.len() + err).saturating_sub(ERROR_TAIL);
        self.errors.drain(..discard);
        self.errors.extend(&buffer[..err]);
        let wrote = self.send(child).map_err(io_failure)?;
        Ok(out + err + wrote > 0)
    }

    /// Closes input as soon as the write finishes. Preserves the tool's own error message if it
    /// rejects the task early.
    fn send(&mut self, child: &mut Child) -> io::Result<usize> {
        let Some(input) = child.stdin.as_mut() else {
            return Ok(0);
        };
        if self.pending.is_empty() {
            child.stdin.take();
            return Ok(0);
        }
        match input.write(&self.pending[..CHUNK.min(self.pending.len())]) {
            Ok(0) => Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => {
                self.pending = &self.pending[n..];
                if self.pending.is_empty() {
                    child.stdin.take();
                }
                Ok(n)
            }
            Err(error) if error.kind() == io::ErrorKind::BrokenPipe => {
                child.stdin.take();
                Ok(0)
            }
            Err(error) if retry(&error) => Ok(0),
            Err(error) => Err(error),
        }
    }

    /// Strips the trailing carriage return and passes the complete line to the tool's own reader.
    fn emit(&mut self, progress: &mut dyn FnMut(Progress)) -> Result<(), RunFailure> {
        let text = std::str::from_utf8(&self.line)
            .map_err(|error| failure(FailureReason::Unreadable, error))?;
        if let Some(step) = self.reader.line(text.trim_end_matches('\r')) {
            progress(step);
        }
        self.line.clear();
        Ok(())
    }

    /// Passes the last line to the reader even without a trailing newline, then determines the
    /// result from the exit code and standard error.
    pub(super) fn finish(
        mut self,
        exit: Option<i32>,
        prompt: &str,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<Answer, RunFailure> {
        if !self.line.is_empty() {
            self.emit(progress)?;
        }
        let errors = String::from_utf8_lossy(self.errors.make_contiguous());
        self.reader
            .finish(exit, &errors)
            .map_err(|failure| super::tool_failure(failure, &errors, prompt))
    }
}

/// Closes this end of the pipe at EOF. If data is temporarily unavailable, defers the read to the
/// next pass.
fn read(pipe: &mut Option<impl Read>, buffer: &mut [u8]) -> io::Result<usize> {
    let Some(stream) = pipe.as_mut() else {
        return Ok(0);
    };
    match stream.read(buffer) {
        Ok(0) => {
            pipe.take();
            Ok(0)
        }
        Err(error) if retry(&error) => Ok(0),
        result => result,
    }
}

/// Allows a retry when a nonblocking pipe is temporarily unavailable or a system signal interrupts
/// the operation.
fn retry(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
    )
}
