//! Extracts a short preview using secret ranges from the entire file. Parses the full file only
//! once and shows this preview first when opening larger files.

use std::ops::Range;

use crate::redact;

/// Small files can wait for complete annotations without using extra snapshot memory.
const MIN_FILE: usize = 16 * 1024;
/// The preview size stays bounded even when a single line is very long.
const SCREEN_BYTES: usize = 4 * 1024;
/// A multiline preview doesn't need lines beyond the first screen.
const SCREEN_LINES: usize = 40;

/// Generates a masked preview once the scan has parsed the entire file structure. Masks any secret
/// crossing the end of the preview in full.
pub(super) fn first_screen(text: &str, secrets: &[Range<usize>]) -> Option<String> {
    if text.len() < MIN_FILE {
        return None;
    }
    let mut end = text.floor_char_boundary(SCREEN_BYTES);
    if let Some((newline, _)) = text[..end].match_indices('\n').nth(SCREEN_LINES - 1) {
        end = newline;
    }
    let mut output = String::new();
    let mut at = 0;
    for secret in secrets.iter().take_while(|range| range.start < end) {
        output.push_str(&text[at..secret.start]);
        output.push_str(redact::MASK);
        at = secret.end.min(end);
    }
    output.push_str(&text[at..end]);
    let screen = output.floor_char_boundary(SCREEN_BYTES);
    output.truncate(screen);
    Some(output)
}
