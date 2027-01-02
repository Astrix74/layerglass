//! Aligns matching lines in the originals, applies the same masking to both sides, and generates
//! the displayed diff from the masked text.

use std::ops::Range;

use layerglass_core::{masked_file, masked_file_pair};

use super::{Record, Version};

/// An addition or deletion has text on only one side. When both sides have text, renaming a key
/// mustn't expose an unchanged value on the other side.
pub(super) fn render(file: &Record, after: Option<&Version>) -> Option<(String, String)> {
    let path = &file.path;
    match (file.before.as_ref(), after) {
        (Some(a), Some(b)) => masked_file_pair(path, &a.bytes, &b.bytes, aligned),
        (Some(a), None) => Some((masked_file(path, &a.bytes)?, String::new())),
        (None, Some(b)) => Some((String::new(), masked_file(path, &b.bytes)?)),
        (None, None) => Some((String::new(), String::new())),
    }
}

/// All lines between diff hunks with no context are identical. Walks forward through the hunks and
/// records the byte ranges of matching lines in the originals.
fn aligned(before: &str, after: &str) -> Vec<(Range<usize>, Range<usize>)> {
    let patch = diffy::DiffOptions::new()
        .set_context_len(0)
        .create_patch(before, after);
    let mut out = Vec::new();
    let mut old = before.split_inclusive('\n');
    let mut new = after.split_inclusive('\n');
    let (mut line, mut a, mut b) = (0, 0, 0);
    for hunk in patch.hunks() {
        let (removed, added) = (hunk.old_range(), hunk.new_range());
        // Deleted line numbers start at 1. A pure insertion gives the number of lines before the
        // insertion point.
        let start = removed.start() - usize::from(!removed.is_empty());
        let unchanged = start - line;
        if unchanged > 0 {
            let len: usize = old.by_ref().take(unchanged).map(str::len).sum();
            new.by_ref().take(unchanged).for_each(drop);
            out.push((a..a + len, b..b + len));
            a += len;
            b += len;
        }
        line = start + removed.len();
        let mut deleted = old.by_ref().take(removed.len());
        let mut inserted = new.by_ref().take(added.len());
        for _ in 0..removed.len().max(added.len()) {
            let left = deleted.next().unwrap_or_default();
            let right = inserted.next().unwrap_or_default();
            // A key renamed on the same line leaves the value and its preceding separator
            // unchanged. Require at least one matching byte before the value so an old value that
            // happens to be a suffix of the new one doesn't count as a rename.
            let same = left
                .bytes()
                .rev()
                .zip(right.bytes().rev())
                .take_while(|(x, y)| x == y)
                .count();
            a += left.len();
            b += right.len();
            if same > 1 {
                out.push((a - same + 1..a, b - same + 1..b));
            }
        }
    }
    if a < before.len() {
        out.push((a..before.len(), b..after.len()));
    }
    out
}

/// Returns the diff between two texts without filenames, followed by the numbers of added and
/// deleted lines.
pub(super) fn patch(before: &str, now: &str) -> (String, u32, u32) {
    let patch = diffy::create_patch(before, now);
    let mut added = 0;
    let mut removed = 0;
    for line in patch.hunks().iter().flat_map(|h| h.lines()) {
        match line {
            diffy::Line::Insert(_) => added += 1,
            diffy::Line::Delete(_) => removed += 1,
            diffy::Line::Context(_) => {}
        }
    }
    const FILE_HEADER: &str = "--- original\n+++ modified\n";
    let mut diff = patch.to_string();
    if diff.starts_with(FILE_HEADER) {
        diff.drain(..FILE_HEADER.len());
    }
    (diff, added, removed)
}
