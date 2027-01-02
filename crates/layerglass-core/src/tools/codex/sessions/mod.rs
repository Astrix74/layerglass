//! The configuration page uses Codex session records to show where Codex has run and when it last
//! ran in each directory. The sessions page uses the records to display each session.
//!
//! Codex stores each session in `<configuration
//! folder>/sessions/<year>/<month>/<day>/rollout-*.jsonl`. The first line contains session metadata
//! (`"type":"session_meta"`), including the working directory in `payload.cwd`. The official
//! documentation doesn't describe this format. These observations come from this Mac. Records can
//! span hundreds of MB, and the first line includes the full system instructions. To discover
//! project directories, `folders` reads only the first `HEAD_BYTES` bytes of each file, checks the
//! record type, and keeps only the working directory from that header.
//!
//! Archived records in `archived_sessions/` still contribute projects and last use times. The
//! official troubleshooting guide covers archived sessions. `project.rs` calls `folders` when
//! listing projects.

/// Content shown when an action expands.
mod body;
/// How each kind of content is classified and displayed.
mod content;
/// Where session records live and how to open them.
mod format;
/// The runtime environment and usage totals by segment.
mod info;
/// Event selection for both history modes and conversion of legacy records.
mod legacy;
/// Interprets records one line at a time.
mod reader;
/// Fields used from a single record line.
mod records;
/// Command calls and output in older sessions.
mod shell;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::format::json::{self, Json};
use crate::fs::paths;
use crate::fs::walk;
use crate::sources::text;
pub(super) use format::Rollouts;

/// Number of bytes to read from the start of each session record. On this Mac, `cwd` appears within
/// the first 450 bytes of the first line. This limit leaves ample room.
const HEAD_BYTES: usize = 8 * 1024;

/// The session filename prefix. The directory may contain other files, so only names with this
/// prefix qualify.
const SESSION_PREFIX: &str = "rollout-";

/// Maps directories from active and archived sessions under the setup directory `home` to the
/// latest available record modification time in Unix seconds, or `None` if no time is available.
pub(super) fn folders(home: &Path) -> HashMap<PathBuf, Option<u64>> {
    let mut out: HashMap<PathBuf, Option<u64>> = HashMap::new();
    for file in files(home) {
        let Some(cwd) = text::read_start(&file, HEAD_BYTES).and_then(|head| cwd_of(&head)) else {
            continue;
        };
        let time = paths::modified(&file);
        // Keep only the most recent available session time for each directory.
        let newest = out.entry(PathBuf::from(cwd)).or_insert(time);
        *newest = (*newest).max(time);
    }
    out
}

/// All session records, including archives. Codex stores active records in directories nested by
/// year, month and day and archived records directly in `archived_sessions`. Includes only `.jsonl`
/// files starting with `rollout-`.
fn files(home: &Path) -> Vec<PathBuf> {
    let mut folders = vec![home.join("sessions")];
    // Descend through the year, month and day directories in order.
    for _ in 0..3 {
        folders = folders.iter().flat_map(|f| walk::folders_in(f)).collect();
    }
    folders.push(home.join("archived_sessions"));
    folders
        .iter()
        .flat_map(|folder| walk::files_in(folder, "jsonl"))
        .filter(|file| {
            file.file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with(SESSION_PREFIX))
        })
        .collect()
}

/// Extracts the working directory from the opening bytes `head` of a session record. Returns `cwd`
/// if the first line contains session metadata, or `None` if the metadata or field is missing. The
/// first line may be truncated, so the reader looks up the value by key instead of parsing a
/// complete JSON document.
fn cwd_of(head: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(head);
    let line = text.lines().next()?;
    let root = line.trim_start().strip_prefix('{')?;
    if string_field(root, "type")? != "session_meta" {
        return None;
    }
    let payload = field(root, "payload")?.strip_prefix('{')?;
    string_field(payload, "cwd")
}

/// Accepts only complete string fields in the current object and leaves escape handling to the JSON
/// reader.
fn string_field(object: &str, key: &str) -> Option<String> {
    let value = field(object, key)?;
    let end = string_end(value.as_bytes(), 0)?;
    match json::parse(&value[..=end]).ok()?.value {
        Json::String(text) => Some(text),
        _ => None,
    }
}

/// Searches only direct members after the opening brace. Skips nested arrays, objects and strings
/// and stops at the end of the current object.
fn field<'a>(object: &'a str, key: &str) -> Option<&'a str> {
    let bytes = object.as_bytes();
    let mut depth = 0usize;
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'{' | b'[' => depth += 1,
            b'}' | b']' => depth = depth.checked_sub(1)?,
            b'"' => {
                let end = string_end(bytes, at)?;
                let raw = &object[at + 1..end];
                if depth == 0
                    && (raw == key
                        || (raw.contains('\\')
                            && serde_json::from_str::<String>(&object[at..=end])
                                .is_ok_and(|name| name == key)))
                {
                    let colon = skip_spaces(bytes, end + 1);
                    if bytes.get(colon) == Some(&b':') {
                        return object.get(skip_spaces(bytes, colon + 1)..);
                    }
                }
                at = end;
            }
            _ => {}
        }
        at += 1;
    }
    None
}

/// Finds the closing quote of the JSON string whose opening quote is at `start`. Skips each
/// backslash together with the next character. Returns `None` if the input ends before the string
/// does.
fn string_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut at = start + 1;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 2,
            b'"' => return Some(at),
            _ => at += 1,
        }
    }
    None
}

/// Skips whitespace from `at` and returns the first non-whitespace position.
fn skip_spaces(bytes: &[u8], mut at: usize) -> usize {
    while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
        at += 1;
    }
    at
}

#[cfg(test)]
#[path = "../../../../tests/unit/tools/codex/sessions.rs"]
mod tests;
