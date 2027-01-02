//! Reads a session file line by line from a given position and records each line's location. The
//! tool may still be writing the last line, so any text without a terminating newline waits until
//! the next read.

use std::fs::File;
use std::hash::{DefaultHasher, Hasher};
use std::io::{self, BufRead, BufReader, Read as _, Seek as _, SeekFrom};

use super::Span;

/// Maximum line length to read. Longer lines are skipped and counted as damaged records.
pub(super) const LONGEST: u64 = 64 * 1024 * 1024;

/// Bytes read from disk at a time.
const BUFFER: usize = 1024 * 1024;

/// The list looks for records that name the session only in this final portion of the file.
pub(super) const ENDING: usize = 64 * 1024;

/// Maximum distance to search backward if the end of the file doesn't specify a model.
pub(super) const BACK: u64 = 4 * 1024 * 1024;

/// Finds a complete record near the end, looking back up to one record length without crossing
/// `floor`. If no boundary is found, returns zero when the search reached the file start and `end`
/// otherwise.
pub(super) fn tail_start(mut file: &File, end: u64, floor: u64) -> io::Result<u64> {
    if end <= ENDING as u64 {
        return Ok(0);
    }
    let limit = end.saturating_sub(LONGEST + 1).max(floor);
    let mut buffer = vec![0; ENDING + 1];
    let mut right = end;
    let mut newline = false;
    while right > limit {
        let left = limit.max(right.saturating_sub(buffer.len() as u64));
        let bytes = &mut buffer[..(right - left) as usize];
        file.seek(SeekFrom::Start(left))?;
        file.read_exact(bytes)?;
        if right == end
            && let Some(first) = bytes.iter().position(|b| *b == b'\n')
            && bytes[first + 1..].contains(&b'\n')
        {
            return Ok(left + first as u64 + 1);
        }
        for (i, byte) in bytes.iter().enumerate().rev() {
            if *byte == b'\n' {
                if newline {
                    return Ok(left + i as u64 + 1);
                }
                newline = true;
            }
        }
        right = left;
    }
    Ok(if limit == 0 { 0 } else { end })
}

/// Hashes 4 KiB at each end of the range already read to detect when the same file has been
/// truncated and extended again.
pub(super) fn fingerprint(mut file: &File, end: u64) -> io::Result<u64> {
    let mut hash = DefaultHasher::new();
    let mut buffer = [0; 4096];
    let width = buffer.len() as u64;
    let first = end.min(width);
    let last = end.saturating_sub(width).max(first);
    for (offset, length) in [(0, first), (last, end - last)] {
        if length > 0 {
            file.seek(SeekFrom::Start(offset))?;
            let bytes = &mut buffer[..length as usize];
            file.read_exact(bytes)?;
            hash.write(bytes);
        }
    }
    Ok(hash.finish())
}

/// A line read from the file.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Line<'a> {
    Text(&'a str, Span),
    /// The line is too long or isn't valid UTF-8.
    Damaged,
}

/// Reads from `from` to `to`, passing complete lines to `each` in order until it returns `false`.
/// Returns the position for the next read.
pub(super) fn read(
    file: &File,
    from: u64,
    to: u64,
    each: impl FnMut(Line<'_>) -> bool,
) -> io::Result<u64> {
    let mut file = file;
    file.seek(SeekFrom::Start(from))?;
    let input = BufReader::with_capacity(BUFFER, file.take(to.saturating_sub(from)));
    split(input, from, LONGEST, each)
}

/// Splits `input` into lines starting at file offset `at`. Keeps up to `longest` bytes per line.
fn split(
    mut input: impl BufRead,
    mut at: u64,
    longest: u64,
    mut each: impl FnMut(Line<'_>) -> bool,
) -> io::Result<u64> {
    let mut line = Vec::new();
    loop {
        line.clear();
        let mut length = (&mut input).take(longest).read_until(b'\n', &mut line)? as u64;
        let ended = line.last() == Some(&b'\n');
        if !ended {
            // Skip to the next line without buffering an overlong line. A missing newline at the
            // end means the line is incomplete.
            match (length == longest).then(|| skip(&mut input)).transpose()? {
                Some(Some(rest)) => length += rest,
                _ => return Ok(at),
            }
        }
        let start = at;
        at += length;
        while matches!(line.last(), Some(b'\n' | b'\r')) {
            line.pop();
        }
        if line.is_empty() {
            continue;
        }
        let span = Span::Line {
            at: start,
            len: line.len().try_into().unwrap_or(u32::MAX),
        };
        let read = match std::str::from_utf8(&line) {
            Ok(text) if ended => Line::Text(text, span),
            _ => Line::Damaged,
        };
        if !each(read) {
            return Ok(at);
        }
    }
}

/// Skips to the next line and returns the number of bytes skipped. Returns `None` if no newline
/// follows.
fn skip(input: &mut impl BufRead) -> io::Result<Option<u64>> {
    let mut skipped = 0;
    loop {
        let near = input.fill_buf()?;
        if near.is_empty() {
            return Ok(None);
        }
        let end = near.iter().position(|byte| *byte == b'\n');
        let read = end.map_or(near.len(), |end| end + 1);
        input.consume(read);
        skipped += read as u64;
        if end.is_some() {
            return Ok(Some(skipped));
        }
    }
}

/// Reads the line at `span`.
pub(super) fn one(file: &File, span: Span) -> io::Result<String> {
    let Span::Line { at, len } = span else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    let mut file = file;
    file.seek(SeekFrom::Start(at))?;
    let mut text = String::with_capacity(len as usize);
    file.take(u64::from(len)).read_to_string(&mut text)?;
    Ok(text)
}

#[cfg(test)]
#[path = "../../tests/unit/sessions/lines.rs"]
mod tests;
