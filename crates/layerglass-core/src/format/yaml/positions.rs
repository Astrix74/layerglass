//! Converts yaml-rust2 line and column markers to UTF-8 byte offsets. In 0.13, ordinary scanning
//! advances columns by character, while optimized block reads advance by byte. Each block ends at a
//! line boundary, so end columns are capped at the actual line length. Other positions use
//! character columns to avoid misalignment after Chinese characters or emoji.

use yaml_rust2::scanner::Marker;

/// The byte offset of each source character and the starting character index of each line.
pub(super) struct Positions {
    /// The starting UTF-8 byte offset of each character, followed by the full text length.
    bytes: Vec<usize>,
    /// The starting index of each line in `bytes`. Line numbers start at one.
    lines: Vec<usize>,
}

impl Positions {
    /// Builds the conversion table in one pass over the source. Subsequent queries need only table
    /// lookups.
    pub(super) fn new(text: &str) -> Self {
        let mut bytes = Vec::new();
        let mut lines = vec![0];
        for (index, (byte, character)) in text.char_indices().enumerate() {
            bytes.push(byte);
            if character == '\n' {
                lines.push(index + 1);
            }
        }
        bytes.push(text.len());
        Self { bytes, lines }
    }

    /// Returns a marker's byte offset in the source. Markers beyond the last line map to the end of
    /// the text.
    pub(super) fn byte(&self, mark: Marker) -> usize {
        let line = mark.line().saturating_sub(1);
        let start = self
            .lines
            .get(line)
            .copied()
            .unwrap_or(self.bytes.len() - 1);
        let end = self
            .lines
            .get(line + 1)
            .map_or(self.bytes.len() - 1, |next| next - 1);
        self.bytes[start.saturating_add(mark.col()).min(end)]
    }
}
