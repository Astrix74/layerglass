//! Splits OpenClaw patches by file. The list returned by the tool determines what changed. The
//! patch supplies only line counts and content for expanded views.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/apply-patch-parse.ts>

use crate::fs::paths;
use crate::model::PartKind;
use crate::sessions::{Index, Part, index::Change};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Keeps only line counts per target until the tool finishes. Resolves relative paths in the list
/// against the session directory.
#[derive(Default)]
pub(super) struct Patch {
    counts: HashMap<PathBuf, (u32, u32)>,
}

impl Patch {
    /// If a section can't be parsed, excludes even the lines already read from that section.
    pub(super) fn parse(input: &str, folder: Option<&str>) -> Self {
        let mut patch = Self::default();
        let Some(input) = bounded(input) else {
            return patch;
        };
        for section in sections(input) {
            if let Some((added, removed)) = section.lines() {
                let key = path(folder, section.target);
                let counts = patch.counts.entry(key).or_default();
                counts.0 += added;
                counts.1 += removed;
            }
        }
        patch
    }

    /// Doesn't estimate line counts for whole-file deletions. Registers files even when no
    /// corresponding patch section is found.
    pub(super) fn confirmed(mut self, index: &mut Index, number: usize, summary: &Value) {
        for key in ["added", "modified", "deleted"] {
            for file in summary[key]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                let (added, removed) = if key == "deleted" {
                    (0, 0)
                } else {
                    self.counts
                        .remove(&path(index.folder.as_deref(), file))
                        .unwrap_or_default()
                };
                index.change(
                    number,
                    Change {
                        path: file.to_owned(),
                        created: key == "added",
                        deleted: key == "deleted",
                        added,
                        removed,
                    },
                );
            }
        }
    }
}

/// Accepts an outer EOF wrapper. Excludes patches without a start or end marker from the count.
fn bounded(input: &str) -> Option<&str> {
    let input = input.trim();
    let (first, rest) = input.split_once('\n')?;
    let input = if matches!(first.trim_end(), "<<EOF" | "<<'EOF'" | "<<\"EOF\"") {
        let (patch, end) = rest.rsplit_once('\n')?;
        if end.trim() != "EOF" {
            return None;
        }
        patch.trim()
    } else {
        input
    };
    (input.lines().next()?.trim() == "*** Begin Patch"
        && input.lines().next_back()?.trim() == "*** End Patch")
        .then_some(input)
}

/// Compares paths only in memory without checking whether the files still exist.
fn path(folder: Option<&str>, file: &str) -> PathBuf {
    paths::normalize(&Path::new(folder.unwrap_or_default()).join(file))
}

/// The original patch text for one file. After a move, only the destination path appears in the
/// tool's result list.
struct Section<'a> {
    source: &'a str,
    target: &'a str,
    raw: &'a str,
}

impl Section<'_> {
    /// Recognizes only the tool's own patch format. Counts added lines even if they start with
    /// three plus signs.
    fn lines(&self) -> Option<(u32, u32)> {
        let mut lines = self.raw.lines();
        let head = lines.next()?;
        let add = head.starts_with("*** Add File: ");
        if !add && !head.starts_with("*** Update File: ") {
            return None;
        }
        let mut added = 0;
        let mut removed = 0;
        let mut needs_line = false;
        for (n, line) in lines.enumerate() {
            if line.starts_with('+') {
                added += 1;
            } else if add {
                return None;
            } else if line.starts_with('-') {
                removed += 1;
            } else if n == 0 && line.starts_with("*** Move to: ") {
                continue;
            } else if line == "@@" || line.starts_with("@@ ") {
                if needs_line {
                    return None;
                }
                needs_line = true;
                continue;
            } else if line == "*** End of File" {
                continue;
            } else if !line.is_empty() && !line.starts_with(' ') {
                return None;
            }
            needs_line = false;
        }
        (!needs_line).then_some((added, removed))
    }
}

/// Splits at file headers and preserves the original text. Move destinations and end-of-file
/// markers stay in the same section.
fn sections(input: &str) -> impl Iterator<Item = Section<'_>> {
    let mut start = None;
    input
        .match_indices("\n*** ")
        .map(|(offset, _)| offset + 1)
        .filter(|&at| {
            [
                "*** Add File: ",
                "*** Update File: ",
                "*** Delete File: ",
                "*** End Patch",
            ]
            .iter()
            .any(|marker| input[at..].starts_with(marker))
        })
        .chain([input.len()])
        .filter_map(move |end| {
            let raw = &input[start.replace(end)?..end];
            let mut lines = raw.lines();
            let head = lines.next()?;
            let source = ["*** Add File: ", "*** Update File: ", "*** Delete File: "]
                .into_iter()
                .find_map(|prefix| head.strip_prefix(prefix))?
                .trim();
            let target = lines
                .next()
                .and_then(|s| s.strip_prefix("*** Move to: "))
                .map_or(source, str::trim);
            Some(Section {
                source,
                target,
                raw,
            })
        })
}

/// Passes each file separately through the shared masking process.
pub(super) fn parts(input: &str, kind: PartKind) -> Vec<Part> {
    sections(input)
        .map(|s| Part::of_file(kind, s.source, s.target, s.raw.to_owned()))
        .collect()
}
