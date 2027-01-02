//! Stable IDs are hashes of identifying information, such as a file's path or an item's containing
//! file and parent. List order doesn't affect them. Rereading configuration preserves IDs for the
//! same files and items, so an open detail view stays in place. Readers use `id` here for files,
//! items, setups, and projects.

use std::path::{Path, PathBuf};

/// Uses a fixed 64-bit FNV-1a algorithm to keep IDs stable across versions. Appends a zero byte to
/// each part to distinguish identical text split in different places. Multiplication keeps only the
/// low 64 bits on overflow.
fn fnv1a(parts: &[&str]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for part in parts {
        for byte in part.bytes().chain(std::iter::once(0)) {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}

/// Builds an ID from a single letter and a 16-digit hexadecimal hash. `parts` contains the
/// components that identify the object. In debug and test output, `prefix` distinguishes files
/// (`f`), items (`i`), setups (`s`), projects (`p`), and file content revisions (`r`).
pub(crate) fn id(prefix: char, parts: &[&str]) -> String {
    format!("{prefix}{:016x}", fnv1a(parts))
}

/// Derives a project ID from the directory's path so the same directory has the same ID across
/// tools.
pub fn project_id(dir: &Path) -> String {
    // Match the equality rules of `Path`. Remove repeated separators and interior dots, preserving
    // parent components and link spellings so permissions don't merge across directories.
    let normalized: PathBuf = dir.components().collect();
    id('p', &[&normalized.to_string_lossy()])
}

#[cfg(test)]
#[path = "../../tests/unit/model/ids.rs"]
mod tests;
