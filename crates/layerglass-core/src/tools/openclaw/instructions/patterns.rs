//! Expands bootstrap file wildcards in the current workspace. Sorts each pattern's matches in
//! UTF-16 order.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/workspace.ts#L886>
use crate::fs::disk;
use crate::sources::{
    Discovery, private_path,
    references::Watch,
    tree::{MissingDirectory, Pattern},
};
use globset::GlobBuilder;
use std::path::PathBuf;

/// Starts in the directory before the first wildcard. Traverses only as many levels as the pattern
/// requires and skips directory symbolic links.
pub(super) fn expand(scan: &mut Discovery<'_>, name: &str) -> Vec<PathBuf> {
    let pattern = scan.roots.resolve(name, &scan.root);
    let wildcard = |s: &str| s.contains(['*', '?', '{', '[']);
    if !wildcard(name) {
        return vec![pattern];
    }
    let Some(relative) = pattern
        .strip_prefix(&scan.root)
        .ok()
        .and_then(|p| p.to_str())
    else {
        return vec![];
    };
    let relative = relative.replace(std::path::MAIN_SEPARATOR, "/");
    if relative.len() > 4096 {
        scan.catalog.incomplete = true;
        return vec![];
    }
    let Ok(glob) = GlobBuilder::new(&relative).literal_separator(true).build() else {
        return vec![];
    };
    let matcher = glob.compile_matcher();
    let mut start = scan.root.clone();
    for part in relative.split('/').take_while(|part| !wildcard(part)) {
        if part == ".." || part.starts_with('.') || part == "node_modules" {
            return vec![];
        }
        start.push(part);
    }
    if private_path(&start) {
        return vec![];
    }
    scan.watch_dynamic(&start, &scan.root.clone(), Watch::Tree);
    let mut matches = Pattern::new(start, &pattern).files(
        scan,
        MissingDirectory::Ignore,
        |path| {
            path.file_name().is_some_and(|name| {
                !name.to_string_lossy().starts_with('.') && name != "node_modules"
            }) && !private_path(path)
        },
        |scan, path, seen| {
            matches!(seen, disk::Seen::File)
                && path
                    .strip_prefix(&scan.root)
                    .is_ok_and(|p| matcher.is_match(p))
        },
    );
    matches.sort_by(|a, b| {
        a.to_string_lossy()
            .encode_utf16()
            .cmp(b.to_string_lossy().encode_utf16())
    });
    matches
}

#[cfg(test)]
#[path = "../../../../tests/unit/tools/openclaw/instruction_patterns.rs"]
mod tests;
