//! Reads text on demand from the selected setups, checks that it matches the snapshot version, and
//! masks it before searching. The cache and result sources belong to that snapshot.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use crate::Preferences;
use crate::model::{FileState, TextHit, TextSearch};
use crate::reading::FileEntry;
use crate::search::normalized;
use crate::sources::{Masker, text};

/// Each snapshot retains at most 8 MiB of masked text and normalized strings. Files beyond the
/// budget still participate in the current query.
const MAX_CACHED_BYTES: usize = 8 * 1024 * 1024;
/// Even empty text has an ID and a version on disk, so the entry count has a separate limit.
const MAX_CACHED_FILES: usize = 2048;

/// The maximum number of matching lines per file. The interface sorts the results and shows only
/// the first few.
const HITS_PER_FILE: usize = 2;
/// The number of matching lines at which the search stops checking further files.
const MOST_HITS: usize = 200;
/// The maximum number of characters to return from a long line, taken around the matching word.
const LONGEST_LINE: usize = 240;
/// The number of characters to keep before the matching word when shortening a long line.
const BEFORE_FOUND: usize = 60;

/// A file's masked text and its comparison form. Searching the latter ignores case and treats
/// full-width and half-width letters as equivalent.
struct Text {
    /// The file version read to build this search cache.
    stamp: Option<text::FileStamp>,
    /// The text returned in results, with secrets masked.
    shown: String,
    /// The comparison form of `shown` produced by `search::normalized` for matching words. Each
    /// character maps to exactly one character, so lines and characters correspond one to one with
    /// `shown`.
    lower: String,
}

/// Indexes only masked text that matches the version in the report.
enum Indexed {
    Text(Text),
    /// The source has no text or is used to obtain credentials.
    Skip,
    /// This read detected a change to the source. The next search can try again.
    Changed,
}

impl Indexed {
    /// Reads the matching version from a file or fixed preferences source and immediately discards
    /// the original text.
    fn read(entry: &FileEntry, preferences: &dyn Preferences) -> Self {
        if entry.credential || entry.state != FileState::Text {
            return Self::Skip;
        }
        let Some((read, _, secrets)) = entry.read_current(preferences) else {
            return Self::Changed;
        };
        if read.state != FileState::Text {
            return Self::Skip;
        }
        let raw = text::shown(&read.text);
        let shown = Masker::new(raw, &secrets).masked(0..raw.len());
        let lower = normalized(&shown);
        Self::Text(Text {
            stamp: read.stamp,
            shown,
            lower,
        })
    }
}

/// The masked text index for one report. The caller's ordered file IDs determine search scope and
/// priority.
#[derive(Default)]
pub(super) struct Texts(Mutex<Cache>);

/// Favors earlier sources in search order so repeated scans of large directories don't continually
/// evict and reload the same content.
#[derive(Default)]
struct Cache {
    /// Maps IDs to read-only text so callers can match outside the lock.
    entries: HashMap<String, Arc<Indexed>>,
    /// The sum of the actual capacities of both strings. Excludes original files and credential
    /// sources.
    bytes: usize,
}

impl Cache {
    /// Accounts for concurrent searches rereading the same ID. Subtracts the previous capacity
    /// before replacement and removes stale text immediately.
    fn remember(&mut self, id: &str, value: &Arc<Indexed>) {
        if let Some(previous) = self.entries.remove(id)
            && let Indexed::Text(text) = previous.as_ref()
        {
            self.bytes -= text.shown.capacity() + text.lower.capacity();
        }
        let Indexed::Text(text) = value.as_ref() else {
            return;
        };
        let bytes = text.shown.capacity() + text.lower.capacity();
        if self.entries.len() < MAX_CACHED_FILES && bytes <= MAX_CACHED_BYTES - self.bytes {
            self.bytes += bytes;
            self.entries.insert(id.to_owned(), Arc::clone(value));
        }
    }
}

impl Texts {
    /// Indexes only the files needed for this search. Checks each cached source's version on disk
    /// first and rereads the text only if it changed.
    pub(super) fn find<'a>(
        &self,
        registered: &HashMap<String, FileEntry>,
        preferences: &dyn Preferences,
        files: impl Iterator<Item = &'a str>,
        words: &[String],
        cancelled: &impl Fn() -> bool,
    ) -> TextSearch {
        let words: Vec<String> = words.iter().map(|word| normalized(word)).collect();
        let holds_all = |text: &str| words.iter().all(|word| text.contains(word));
        let mut found = TextSearch::default();
        for id in files {
            if cancelled() {
                return TextSearch::default();
            }
            let Some(entry) = registered.get(id) else {
                continue;
            };
            let cached = self
                .0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .entries
                .get(id)
                .cloned();
            // File reads and version checks can run concurrently. Lock only when retrieving or
            // storing immutable cache entries.
            let current = cached.filter(|value| match value.as_ref() {
                Indexed::Text(text) => entry.version_is_current(&text.stamp, preferences),
                Indexed::Skip => true,
                Indexed::Changed => false,
            });
            let indexed = current.unwrap_or_else(|| {
                let result = Arc::new(Indexed::read(entry, preferences));
                if !cancelled() {
                    self.0
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .remember(id, &result);
                }
                result
            });
            if cancelled() {
                return TextSearch::default();
            }
            let text = match indexed.as_ref() {
                Indexed::Skip => continue,
                Indexed::Changed => {
                    found.changed_files = true;
                    continue;
                }
                Indexed::Text(text) if !holds_all(&text.lower) => continue,
                Indexed::Text(text) => text,
            };
            let lines = text.shown.split('\n').zip(text.lower.split('\n'));
            let matches = lines
                .enumerate()
                .take_while(|_| !cancelled())
                .filter(|(_, (_, low))| holds_all(low));
            let remaining = MOST_HITS - found.hits.len();
            for (line_number, (line, low)) in matches.take(HITS_PER_FILE.min(remaining)) {
                found.hits.push(TextHit {
                    file: id.to_owned(),
                    revision: entry.revision.clone(),
                    line: u32::try_from(line_number + 1).unwrap_or(u32::MAX),
                    text: around(line, low, &words[0]),
                });
            }
            if found.hits.len() == MOST_HITS {
                break;
            }
        }
        found
    }
}

/// Returns a full line or, for a long line, up to `LONGEST_LINE` characters starting `BEFORE_FOUND`
/// characters before the matching word. `line` is the original line, `low` is its comparison form,
/// and `word` is the first search term, already normalized. Cuts at character boundaries to avoid
/// splitting a multibyte Chinese character.
fn around(line: &str, low: &str, word: &str) -> String {
    if line.chars().count() <= LONGEST_LINE {
        return line.to_owned();
    }
    // Convert the word's byte offset in the comparison line to a character count, then count that
    // many characters in the original line.
    let found_at = low.find(word).map_or(0, |at| low[..at].chars().count());
    let start = found_at.saturating_sub(BEFORE_FOUND);
    line.chars().skip(start).take(LONGEST_LINE).collect()
}

#[cfg(test)]
#[path = "../../tests/unit/scan/search.rs"]
mod tests;
