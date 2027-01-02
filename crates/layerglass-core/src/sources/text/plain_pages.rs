//! Checks whether complete lines in a large text file can use ordinary text masking without loading
//! the whole file. Masks entire sections for sources that may introduce multiline credentials or
//! structured values. Users can still explicitly reveal the original text for the current file.

use crate::fs::read_scope::MAX_FILE_BYTES;
use std::fs::File;

use crate::redact;

/// Maximum preceding content checked in the background for a long jump. For longer jumps, users can
/// explicitly reveal the original text or continue through verified pages.
const CONTEXT_BUDGET: u64 = MAX_FILE_BYTES * 2;
/// Bytes read from the descriptor at a time when looking for the start of structured content.
const BLOCK: usize = 32 * 1024;

/// Keeps only the verified byte position and the location of the first complex segment. Stores no
/// file text or secrets.
#[derive(Default)]
pub(crate) struct PlainPrefix {
    /// How far the sequential check has progressed.
    checked: u64,
    /// After a multiline structure, secret declaration, or quote appears, subsequent fragments stay
    /// hidden without a syntax tree for the whole file.
    structure: Option<u64>,
}

impl PlainPrefix {
    /// Scans a bounded amount of unchecked preceding text. Sequential paging within the same
    /// snapshot checks only one additional section per page.
    pub(super) fn ordinary_through(&mut self, file: &File, end: u64) -> bool {
        if let Some(at) = self.structure {
            return end <= at;
        }
        if end.saturating_sub(self.checked) > CONTEXT_BUDGET {
            return false;
        }
        let mut bytes = [0; BLOCK];
        while self.checked < end {
            let want = usize::try_from((end - self.checked).min(BLOCK as u64)).unwrap_or(BLOCK);
            let Ok(read) = super::read_at(file, &mut bytes[..want], self.checked) else {
                return false;
            };
            if read == 0 {
                return false;
            }
            if let Some(at) = bytes[..read].iter().position(|&byte| {
                matches!(
                    byte,
                    b'=' | b':'
                        | b'{'
                        | b'['
                        | b'\''
                        | b'"'
                        | b'`'
                        | b'|'
                        | b'>'
                        | b'\\'
                        | b'-'
                        | b'$'
                        | b'@'
                        | b'/'
                        | 0
                )
            }) {
                self.structure = Some(self.checked + at as u64);
                return false;
            }
            self.checked += read as u64;
        }
        true
    }
}

/// Masks incomplete lines at page boundaries as a precaution. Applies the core's usual secret
/// detection rules to all other complete lines.
pub(super) fn complete_lines(page: &str, at_start: bool, at_end: bool) -> String {
    let mut parts = page.split_inclusive('\n').peekable();
    let mut shown = String::new();
    let mut first = true;
    while let Some(line) = parts.next() {
        if first && !at_start || parts.peek().is_none() && !at_end && !line.ends_with('\n') {
            shown.push_str(redact::MASK);
            if line.ends_with('\n') {
                shown.push('\n')
            }
        } else {
            shown.push_str(&redact::mask(line))
        }
        first = false;
    }
    shown
}
