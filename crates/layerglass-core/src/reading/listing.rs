//! Lists configuration files for a kind. Records any directories it can't check under the same
//! kind. Traversal rules are in `fs/walk.rs`.

use std::path::{Path, PathBuf};

use super::Builder;
use crate::fs::walk::{Selection, discover};

impl Builder<'_> {
    /// Recursively finds configuration for a kind. Records any sources it can't check under the
    /// same kind.
    pub(crate) fn files_below(&mut self, dir: &Path, ext: &str) -> Vec<PathBuf> {
        discover(dir, Selection::Recursive(ext), |path| {
            self.unchecked_directory(path)
        })
    }

    /// Works like [`Self::files_below`] but also includes files and subdirectories whose names
    /// start with a dot.
    pub(crate) fn files_below_with_hidden(&mut self, dir: &Path, ext: &str) -> Vec<PathBuf> {
        discover(dir, Selection::RecursiveWithHidden(ext), |path| {
            self.unchecked_directory(path)
        })
    }

    /// Lists configuration files one level deep and records what couldn't be read.
    pub(crate) fn files_in(&mut self, dir: &Path, ext: &str) -> Vec<PathBuf> {
        discover(dir, Selection::Files(ext), |path| {
            self.unchecked_directory(path)
        })
    }

    /// Lists component entry points one level deep and records what couldn't be read.
    pub(crate) fn folders_in(&mut self, dir: &Path) -> Vec<PathBuf> {
        discover(dir, Selection::Folders, |path| {
            self.unchecked_directory(path)
        })
    }
}
