//! Prepares the text and marks for the full file view. A mask replaces each secret. Each secret,
//! reference, and highlighted location gets a mark positioned in UTF-16 units in the masked text,
//! as the editor expects. `Scan::read_file` calls `masked_view` and stores the result in
//! `FileView`.

use std::ops::Range;

use crate::format::markdown::Ref;
use crate::format::position::{count, utf16};
use crate::model::{Bilingual, KindId, Mark, MarkKind};
use crate::redact::MASK;

/// A byte range to mark in the original text. It can identify a documented key, an item listed
/// under a kind, or the location of a parse error.
pub(super) struct Spot {
    pub(super) at: Range<usize>,
    /// The kind of mark, either `Key`, `Defines`, or `Error`.
    pub(super) kind: MarkKind,
    /// For a key, the path of the settings key or the action of the keyboard shortcut.
    pub(super) key: Option<String>,
    /// The description of this key from the documentation.
    pub(super) note: Option<&'static Bilingual>,
    /// The kind of item defined here.
    pub(super) defines: Option<KindId>,
    /// The ID of the item that opens when the user clicks the mark.
    pub(super) item: Option<String>,
}

/// The destination of a reference in the text, as determined by the scan.
pub(super) struct Target {
    /// The kind of mark for an import, link, folder, or missing target.
    pub(super) kind: MarkKind,
    /// The item representing the imported file itself. Clicking opens this item.
    pub(super) item: Option<String>,
    /// The referenced file's ID, available only for files registered in this scan.
    pub(super) file: Option<String>,
}

/// Returns the text with secrets masked and all its marks. `text` is the original text for display.
/// `secrets` contains the byte ranges of secrets, each within one line. `refs` holds Markdown
/// references and `spots` holds locations to mark. `resolve` identifies each reference's
/// destination. A result of `None` leaves the reference unmarked. Processes one line at a time.
/// Since masks and original values can differ in length, mark positions are calculated in the
/// masked text. Sorts marks by line and starting position.
pub(super) fn masked_view(
    text: &str,
    secrets: &[Range<usize>],
    refs: &[Ref],
    spots: &[Spot],
    resolve: impl Fn(&Ref) -> Option<Target>,
) -> (String, Vec<Mark>) {
    let mut shown = String::with_capacity(text.len());
    let mut marks = Vec::new();
    // Markdown references and masks are already in position order. Merge declaration marks from
    // multiple readers with a stable sort by start position to preserve ties.
    let mut spots: Vec<_> = spots.iter().collect();
    spots.sort_by_key(|spot| spot.at.start);
    let mut spots = spots.into_iter().peekable();
    let mut refs = refs.iter().peekable();
    let mut next_secret = 0;
    let mut line_start = 0;
    let mut endpoints = Vec::new();
    for (n, line) in text.split('\n').enumerate() {
        let line_end = line_start + line.len();
        let first = next_secret;
        while secrets.get(next_secret).is_some_and(|s| s.end <= line_end) {
            next_secret += 1;
        }
        let here = &secrets[first..next_secret];
        let first_mark = marks.len();
        // Line numbers in file annotations start at 1.
        let mark = |kind: MarkKind| Mark {
            line: count(n + 1),
            start: 0,
            end: 0,
            kind,
            secret: None,
            key: None,
            note: None,
            defines: None,
            item: None,
            file: None,
        };
        // Store endpoints temporarily as byte offsets in the original text. Mask and convert to
        // columns in one pass in position order so long lines don't require rescanning the prefix
        // for every key.
        let mut append = |start: usize, end: usize, mark: Mark| {
            endpoints.push((start, marks.len(), false));
            endpoints.push((end, marks.len(), true));
            marks.push(mark);
        };
        for (index, secret) in here.iter().enumerate() {
            append(
                secret.start,
                secret.end,
                Mark {
                    secret: Some(count(first + index)),
                    ..mark(MarkKind::Secret)
                },
            );
        }
        while let Some(r) = refs.next_if(|r| r.line == n) {
            let start = line_start + r.start;
            let end = line_start + r.end;
            // A reference covered by a mask can't become a clickable link.
            let next = here.partition_point(|s| s.end <= start);
            if here.get(next).is_some_and(|s| s.start < end) {
                continue;
            }
            if let Some(target) = resolve(r) {
                append(
                    start,
                    end,
                    Mark {
                        item: target.item,
                        file: target.file,
                        ..mark(target.kind)
                    },
                );
            }
        }
        while let Some(s) = spots.next_if(|s| s.at.start <= line_end) {
            append(
                // A parser error offset can fall inside a UTF-8 character. Extend the mark to valid
                // character boundaries.
                text.floor_char_boundary(s.at.start),
                text.ceil_char_boundary(s.at.end.clamp(s.at.start, line_end)),
                Mark {
                    key: s.key.clone(),
                    note: s.note.cloned(),
                    defines: s.defines,
                    item: s.item.clone(),
                    ..mark(s.kind)
                },
            );
        }
        endpoints.sort_unstable_by_key(|&(byte, _, _)| byte);
        let mut from = line_start;
        let mut column = 0;
        let mut hidden = here.iter().peekable();
        for (byte, index, end) in endpoints.drain(..) {
            // The start of a secret maps to the start of the mask. Interior positions and the end
            // map to the end of the mask.
            while let Some(secret) = hidden.next_if(|s| s.start < byte) {
                shown.push_str(&text[from..secret.start]);
                shown.push_str(MASK);
                column += utf16(&text[from..secret.start]) + utf16(MASK);
                from = secret.end;
            }
            if byte > from {
                let segment = &text[from..byte];
                shown.push_str(segment);
                column += utf16(segment);
                from = byte;
            }
            if end {
                marks[index].end = column;
            } else {
                marks[index].start = column;
            }
        }
        shown.push_str(&text[from..line_end]);
        marks[first_mark..].sort_by_key(|m| m.start);
        shown.push('\n');
        // The next line starts after this line's `\n`.
        line_start = line_end + 1;
    }
    // Remove the extra `\n` after the last line.
    shown.pop();
    (shown, marks)
}

#[cfg(test)]
#[path = "../../tests/unit/scan/marks.rs"]
mod tests;
