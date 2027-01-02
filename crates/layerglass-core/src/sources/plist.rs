//! Converts local XML or binary plists to JSON with stable ordering. Byte reads use the same
//! locality and credential checks as text files. Parsing limits depth and expanded size, and the
//! final JSON has a 4 MiB cap. Returns a status on failure and keeps raw parser errors out of the
//! report.

/// Limits plist depth and expansion during deserialization with serde.
mod value;

use std::io::{self, Write};
use std::path::Path;

use crate::fs::read_scope::MAX_FILE_BYTES;
use crate::model::FileState;
use crate::sources::text::{self, Read};

/// Reads the top-level plist dictionary and converts it to text for normal JSON processing. Line
/// numbers refer to the JSON generated here.
pub(super) fn read(path: &Path) -> Read {
    let (bytes, stamp) = match text::bytes(path) {
        Ok(bytes) => bytes,
        Err(read) => return read,
    };
    let size = bytes.len() as u64;
    let parsed = match value::read(bytes) {
        Ok(parsed) => parsed,
        Err(state) => return Read::blocked(state, size).with_stamp(stamp),
    };
    if !parsed.0.is_object() {
        return Read::blocked(FileState::InvalidPlist, size).with_stamp(stamp);
    }
    // The default serde_json Map sorts by key. The same configuration yields identical text
    // regardless of XML or binary encoding and original key order.
    let mut output = BoundedText(Vec::new());
    if serde_json::to_writer_pretty(&mut output, &parsed.0).is_err() {
        return Read::blocked(FileState::TooLarge, size).with_stamp(stamp);
    }
    match String::from_utf8(output.0) {
        Ok(text) => Read::text(text, size),
        Err(_) => Read::blocked(FileState::Unreadable, size),
    }
    .with_stamp(stamp)
}

/// An in-memory buffer for JSON output that stops writes before they exceed the limit.
struct BoundedText(Vec<u8>);

impl Write for BoundedText {
    /// Receives a chunk of serialized output and checks the final size limit before appending
    /// bytes.
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > (MAX_FILE_BYTES as usize).saturating_sub(self.0.len()) {
            return Err(io::Error::other("configuration exceeds the size limit"));
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    /// The buffer resides in memory and needs no flush to an external destination.
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
