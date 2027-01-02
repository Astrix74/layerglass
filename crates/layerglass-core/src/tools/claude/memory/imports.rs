//! Builds items for the CLAUDE.md section from an instructions file and its imports. Follows `@`
//! imports recursively and records every import and Markdown link. Both the tool and project page
//! readers in `memory/mod.rs` call `add`.
//!
//! See "Import additional files" in <https://code.claude.com/docs/en/memory>.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::options::Options;
use crate::format::markdown::{self, Ref, RefKind};
use crate::fs::paths::{self, Roots};
use crate::model::ids;
use crate::model::{
    Detail, FileState, Group, Item, Lines, Memory, MemoryOff, ReferenceProblem, Source, Use,
    UseHow, UseState, Written,
};
use crate::reading::Builder;
use crate::redact;
use crate::sources::Loaded;

/// Imports can nest up to four levels deep (see "Import additional files" in memory).
const MAX_HOPS: u32 = 4;

/// When several paths lead to the same instructions, startup reads take precedence over on-demand
/// reads.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Timing {
    /// A file read directly at startup or one of its imports.
    Start,
    /// A path-specific rule or memory topic and its imports.
    OnDemand,
}

/// Bases the item ID on the real file. File IDs and references retain the original path.
pub(super) fn instruction_id(real: &Path) -> String {
    ids::id('i', &["claudeMd", "", &Builder::key(real)])
}

/// An instructions file to add to the list.
pub(super) struct Entry {
    /// The file path as written, without resolving symbolic links.
    pub(super) path: PathBuf,
    /// Whether to list the item under CLAUDE.md or rules.
    pub(super) group: Group,
    /// The source can be managed, personal, project, local, or auto memory. Imported files inherit
    /// the importing file's source.
    pub(super) source: Source,
    /// The item ID of the importing file, or `None` if this file wasn't imported.
    pub(super) parent: Option<String>,
    /// Inherits the reason for skipping the parent instructions. The current file also has its own
    /// exclusion checks.
    pub(super) off: Option<MemoryOff>,
    /// The import depth from the topmost file.
    pub(super) hops: u32,
}

/// Formats a reference for the report. Imports show `@` followed by the path, and links show only
/// the path. The containing file is `loaded`, its original text is `text`, and `r` is the reference
/// found there. A path from the original text may contain a secret, as in `@./notes?token=ghp_…`.
/// If the reference overlaps a secret, extracts it again from the masked text. If it's no longer
/// recognizable, masks the entire reference.
fn shown_ref(loaded: Option<&Loaded>, text: &str, line_start: usize, r: &Ref) -> String {
    let written = |r: &Ref| match r.kind {
        RefKind::Import => format!("@{}", r.target),
        RefKind::Link => r.target.clone(),
    };
    let Some(loaded) = loaded else {
        return written(r);
    };
    let range = line_start + r.start..line_start + r.end;
    let masked = loaded.masker().masked(range.clone());
    if text.get(range) == Some(masked.as_str()) {
        return written(r);
    }
    match markdown::refs(&masked).first() {
        Some(again) if again.kind == r.kind => written(again),
        _ => redact::MASK.to_owned(),
    }
}

/// Adds the instructions file `entry` to `items`, followed immediately by its imports, and returns
/// its item ID. The pairs in `chain` hold real paths and item IDs from the topmost file through the
/// parent. Cyclic imports point back to the earlier item to stop recursion.
///
/// Records each `@` import and link as a `Use`. Registers files it finds so the user can open them.
/// Flags network locations, directories, missing files, and imports deeper than four levels.
/// Ignores mentions such as "@team" when the text after `@` neither resembles a path nor resolves
/// to a file.
pub(super) fn add(
    roots: &Roots,
    b: &mut Builder,
    items: &mut Vec<Item>,
    mut entry: Entry,
    chain: &mut Vec<(PathBuf, String)>,
    options: &Options,
    seen: &mut HashMap<String, Timing>,
) -> String {
    entry.off = options.off(&entry.path, entry.source, entry.off, entry.parent.is_none());
    let real = paths::follow(&entry.path).unwrap_or_else(|| entry.path.clone());
    let id = instruction_id(&real);
    if seen.get(&id) == Some(&Timing::Start) {
        return id;
    }
    // Rules found directly in ancestor directories can lie outside the working directory. Only
    // rules linked outside need approval.
    let outside_rule = entry.group == Group::Rules
        && entry.parent.is_none()
        && real != entry.path
        && options.outside(&real, entry.source);
    if outside_rule {
        entry.off = entry.off.or_else(|| options.approval(&real, entry.source));
    }
    // Check `paths` before registering external rules as expected reads to avoid false reports on
    // the source page and in Sharing.
    b.idle(entry.off.is_some() || outside_rule);
    let file = b.file(&entry.path);
    b.idle(false);
    let paths = if entry.group == Group::Rules {
        let header = crate::reading::frontmatter::read(b, &file);
        if outside_rule {
            if header.written("paths").is_some() {
                entry.off = Some(MemoryOff::ExternalRulePaths);
            } else if entry.off.is_none() {
                b.file(&entry.path);
            }
        }
        header.list("paths")
    } else {
        Vec::new()
    };
    // The official memory documentation limits managed-only mode to startup files. Path-specific
    // rules and their imports still need exclusion checks.
    if entry.parent.is_none()
        && Memory::path_scoped(&paths)
        && entry.off == Some(MemoryOff::InstructionMode)
    {
        entry.off = options.off(&entry.path, entry.source, None, false);
        if entry.off.is_none() {
            // Reuse the same content and register the active reader so the "Source files" tab and
            // the kind show the same status.
            b.file(&entry.path);
        }
    }
    let name = entry
        .path
        .file_name()
        .map(|name| redact::mask(&name.to_string_lossy()))
        .unwrap_or_default();
    let timing = match &entry.parent {
        Some(parent) => seen.get(parent).copied().unwrap_or(Timing::OnDemand),
        None if Memory::starts_on_demand(entry.source, &name, &paths) => Timing::OnDemand,
        None => Timing::Start,
    };
    // If a startup path follows an on-demand path to the same file, recompute the entire import
    // chain from the new path.
    if seen.contains_key(&id) && (entry.off.is_some() || timing == Timing::OnDemand) {
        return id;
    }
    let text = b.text(&file).map(str::to_owned).unwrap_or_default();
    // Assume relative imports in a file reached through a symbolic link start in the directory
    // containing the link. The documentation says only that imports are relative to the file
    // containing them.
    let base = entry.path.parent().unwrap_or(Path::new("/")).to_path_buf();
    // Save this file's position in the list. Add its imports first, then insert the file here.
    let at = items.len();
    if entry.off.is_none() {
        seen.insert(id.clone(), timing);
    }
    chain.push((real, id.clone()));
    // Merge only identical paths within this file. A symbolic link may be excluded separately.
    // Later, `seen` merges active paths by real file.
    let mut imported: HashMap<PathBuf, String> = HashMap::new();
    let mut uses = Vec::new();
    // References are already in line order. Advance through line starts incrementally to avoid
    // rescanning the entire prefix for every reference.
    let mut starts = text.match_indices('\n').enumerate().peekable();
    let mut line_start = 0;
    for r in markdown::refs(&text) {
        while let Some((_, (newline, _))) = starts.next_if(|(line, _)| *line < r.line) {
            line_start = newline + 1;
        }
        let target = roots.resolve(&r.target, &base);
        let import = r.kind == RefKind::Import;
        let line = u32::try_from(r.line + 1).unwrap_or(u32::MAX);
        let mut use_ = Use {
            how: if import { UseHow::Import } else { UseHow::Link },
            text: shown_ref(b.loaded(&file), &text, line_start, &r),
            state: UseState::Found,
            item: None,
            file: None,
            problem: None,
            written: import.then(|| Written {
                file: file.clone(),
                lines: Lines {
                    from: line,
                    to: line,
                },
            }),
        };
        if import
            && paths::has_parent_component(Path::new(&r.target))
            && !paths::same_parent_resolution(&roots.written_path(&r.target, &base), &target)
        {
            use_.state = UseState::Unavailable;
            use_.problem = Some(ReferenceProblem::Unavailable);
            uses.push(use_);
            continue;
        }
        let real = match paths::reference_file(&target) {
            Ok(real) => real,
            Err((problem, missing)) => {
                if import
                    && !markdown::looks_like_path(&r.target)
                    && problem != ReferenceProblem::Network
                {
                    continue;
                }
                use_.state = match problem {
                    ReferenceProblem::Network => UseState::Network,
                    ReferenceProblem::Unavailable => UseState::Unavailable,
                    ReferenceProblem::WrongType
                        if !import && paths::real_dir(&target).is_some() =>
                    {
                        UseState::Folder
                    }
                    _ => UseState::Missing,
                };
                if import {
                    use_.problem = Some(problem);
                    if entry.off.is_none()
                        && matches!(
                            problem,
                            ReferenceProblem::Missing
                                | ReferenceProblem::BrokenLink
                                | ReferenceProblem::WrongType
                        )
                    {
                        b.watch_reference(&target);
                        if let Some(real) = missing.filter(|real| real != &target) {
                            b.watch_reference(&real);
                        }
                    }
                }
                uses.push(use_);
                continue;
            }
        };
        // Atomic saves replace directory entries. Watch for both changes to the symbolic link's
        // destination and replacement of the target file. Register only those two filenames so
        // nearby session logs don't trigger refreshes.
        if import && !imported.contains_key(&target) {
            b.watch_reference(&target);
            if target != real {
                b.watch_reference(&real);
            }
        }
        let mut target_off = options.off(&target, entry.source, entry.off, false);
        if import && target_off.is_none() {
            target_off = options.approval(&real, entry.source);
        }
        b.idle(target_off.is_some());
        let target_file = b.file(&target);
        if import
            && matches!(
                b.file_state(&target_file),
                Some(FileState::Unreadable | FileState::TooLarge)
            )
        {
            use_.state = UseState::Unavailable;
            use_.problem = Some(ReferenceProblem::Unavailable);
        }
        use_.file = Some(target_file);
        b.idle(false);
        if r.kind == RefKind::Import {
            if let Some((_, above)) = chain.iter().find(|(p, _)| *p == real) {
                // The import forms a cycle. Point back to the file already being read.
                use_.item = Some(above.clone());
            } else if let Some(done) = imported.get(&target) {
                use_.item = Some(done.clone());
            } else if entry.hops >= MAX_HOPS {
                use_.state = UseState::TooDeep;
                use_.problem = Some(ReferenceProblem::ImportLimit);
            } else {
                let child = Entry {
                    path: target.clone(),
                    group: entry.group,
                    source: entry.source,
                    parent: Some(id.clone()),
                    hops: entry.hops + 1,
                    off: target_off,
                };
                let child = add(roots, b, items, child, chain, options, seen);
                imported.insert(target, child.clone());
                use_.item = Some(child);
            }
        }
        uses.push(use_);
    }
    chain.pop();
    let item = Item {
        id: id.clone(),
        group: entry.group,
        source: entry.source,
        plugin: None,
        name,
        file,
        lines: None,
        detail: Detail::Memory(Memory {
            off: entry.off,
            on_demand: timing == Timing::OnDemand,
            // Headings can contain secrets too. Mask them just like file contents.
            hint: crate::redact::heading(&text),
            parent: entry.parent,
            depth: entry.hops,
            uses,
            paths,
        }),
    };
    // Insert this file before the files imported while reading it.
    items.insert(at, item);
    id
}

/// Keeps the active chain when a disabled path turns up first. All imports already point to the
/// same item for the real file. Files with no active path keep the original reason they were
/// disabled. Ordinary Markdown links retain only the relationship between files.
pub(super) fn prefer_active(items: &mut Vec<Item>, seen: &HashMap<String, Timing>) {
    // An active path can move only from on-demand loading to startup, so the last active entry has
    // the earliest load time. Filter in reverse, then restore source order.
    let mut retained = std::collections::HashSet::new();
    items.reverse();
    items.retain(|item| {
        let inactive = matches!(&item.detail, Detail::Memory(memory) if memory.off.is_some());
        (!inactive || !seen.contains_key(&item.id)) && retained.insert(item.id.clone())
    });
    items.reverse();
}
