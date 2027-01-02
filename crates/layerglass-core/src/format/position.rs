//! Converts positions and lengths. Reports use `u32` for line numbers, column numbers, and file
//! sizes. Columns count UTF-16 code units. Format parsing, highlighting, and file registration
//! share these two functions.

/// Returns the length in UTF-16 code units, as used by editors and Swift text views. For example,
/// `字` takes one unit and `😀` takes two.
pub(crate) fn utf16(text: &str) -> u32 {
    count(text.encode_utf16().count())
}

/// Converts counts and lengths to the `u32` used in reports. Returns the type's maximum value if
/// the input is out of range.
pub(crate) fn count(n: impl TryInto<u32>) -> u32 {
    n.try_into().unwrap_or(u32::MAX)
}
