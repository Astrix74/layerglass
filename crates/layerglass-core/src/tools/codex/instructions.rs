//! Codex AGENTS.md instructions. For user instructions in the Codex directory, only the first
//! nonempty file counts. A nonempty `AGENTS.override.md` takes precedence over `AGENTS.md` (see
//! "How Codex discovers guidance" in
//! <https://learn.chatgpt.com/docs/agent-configuration/agents-md>). Project instructions are
//! selected at each level from the nearest root marker down to the working directory and share a
//! total byte budget.
//!
//! `tools/codex/mod.rs` calls `kind` to build the AGENTS.md tab on the tool page, and
//! `tools/codex/project.rs` calls `in_project`. Each file has the `CodexInstructions` role so the
//! full file view leaves `@` unmarked. Codex doesn't process imports.

use std::path::{Path, PathBuf};

use super::config::{self, Effective};
use crate::format::json::{Json, Node};
use crate::format::markdown;
use crate::fs::paths;
use crate::model::ids;
use crate::model::{Detail, FileRole, Group, Item, Kind, KindId, Lines, Memory, MemoryOff, Source};
use crate::reading::Builder;
use crate::sources::text;

/// Reads user instructions from `AGENTS.override.md` in the Codex directory, falling back to
/// `AGENTS.md` if the override is empty or missing. `home` is this setup's directory.
pub(super) fn kind(home: &Path, b: &mut Builder) -> Kind {
    let names = [
        PathBuf::from("AGENTS.override.md"),
        PathBuf::from("AGENTS.md"),
    ];
    let mut items = Vec::new();
    if let Some(item) =
        instruction_from(home, &names, Source::User, usize::MAX, None, b).map(|(item, _)| item)
    {
        items.push(item);
    }
    Kind {
        id: KindId::CodexInstructions,
        files: Vec::new(),
        items,
        unread: Vec::new(),
    }
}

/// Reads project AGENTS.md instructions from the nearest directory with a root marker down to the
/// working directory, at most one file per level (see "How Codex discovers guidance" in
/// <https://learn.chatgpt.com/docs/agent-configuration/agents-md>). At each level, selects the
/// first existing file in this order: `AGENTS.override.md`, `AGENTS.md`, then the names in
/// `project_doc_fallback_filenames`. Skips that level if the file contains only whitespace.
/// `folders` is the directory chain for instructions. Trust disables instruction files only when
/// the active project is explicitly marked as not trusted. See
/// <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core/src/agents_md.rs#L68-L77>.
pub(super) fn in_project(
    folders: &[PathBuf],
    effective: &Effective,
    trust: Option<bool>,
    b: &mut Builder,
) -> Kind {
    let mut names = vec![
        PathBuf::from("AGENTS.override.md"),
        PathBuf::from("AGENTS.md"),
    ];
    names.extend(fallback_names(effective));
    let budget = effective
        .resolved()
        .and_then(|root| root.get("project_doc_max_bytes"))
        .and_then(|value| match &value.node.value {
            Json::Number(text) => text.parse::<usize>().ok(),
            _ => None,
        })
        .unwrap_or(DEFAULT_PROJECT_BYTES);
    let mut remaining = budget;
    let mut items = Vec::new();
    for folder in folders {
        for name in &names {
            b.watch_named_file(folder.join(name));
        }
        if let Some((item, bytes)) = instruction_from(
            folder,
            &names,
            Source::Project,
            remaining,
            (trust == Some(false)).then_some(MemoryOff::Untrusted),
            b,
        ) {
            remaining = remaining.saturating_sub(bytes);
            items.push(item);
        }
    }
    Kind {
        id: KindId::CodexInstructions,
        files: Vec::new(),
        items,
        unread: Vec::new(),
    }
}

/// The default total byte budget for project instructions, from the official guide to AGENTS.md
/// discovery.
const DEFAULT_PROJECT_BYTES: usize = 32 * 1024;

/// Reads `project_doc_fallback_filenames` from `config.toml`. Returns the names in the order
/// written, or an empty list if the key is absent.
fn fallback_names(effective: &Effective) -> Vec<PathBuf> {
    let list = effective
        .resolved()
        .and_then(|root| root.get("project_doc_fallback_filenames"));
    match list.map(|n| &n.node.value) {
        Some(Json::Array(names)) => names
            .iter()
            .filter_map(Node::as_str)
            .filter(|name| config::filename(name))
            .map(PathBuf::from)
            .collect(),
        _ => Vec::new(),
    }
}

/// Selects instructions from a directory and returns the item and the number of bytes it uses. The
/// user directory uses the first nonempty file. A project directory uses the first existing
/// candidate. If that file contains only whitespace, the level supplies no instructions and leaves
/// its budget for subdirectories. Other candidates on disk still appear in the file list marked as
/// having no effect. Keep the project's `off` reason if present. Otherwise, use `ByteLimit` if the
/// allowed prefix is empty or all whitespace. For project selection rules, see
/// <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core/src/agents_md.rs#L332-L395>.
fn instruction_from(
    folder: &Path,
    names: &[PathBuf],
    source: Source,
    remaining: usize,
    off: Option<MemoryOff>,
    b: &mut Builder,
) -> Option<(Item, usize)> {
    let present: Vec<PathBuf> = names
        .iter()
        .map(|name| folder.join(name))
        .filter(|path| paths::real_file(path).is_some())
        .collect();
    // Project instructions use a file name chosen before reading the contents. User instructions
    // can continue to the next nonempty file.
    let candidates = if source == Source::Project {
        1
    } else {
        present.len()
    };
    let selected = present
        .iter()
        .take(candidates)
        .enumerate()
        .find_map(|(at, path)| {
            let bytes = text::read_start(path, crate::fs::read_scope::MAX_FILE_BYTES as usize)?;
            (!String::from_utf8_lossy(&bytes).trim().is_empty()).then_some((at, bytes))
        });
    let used = selected.as_ref().map(|(at, _)| *at);
    let prefix = selected
        .as_ref()
        .map(|(_, bytes)| &bytes[..remaining.min(bytes.len())]);
    let has_text = prefix.is_some_and(|bytes| !String::from_utf8_lossy(bytes).trim().is_empty());
    let off = off.or_else(|| (!has_text).then_some(MemoryOff::ByteLimit));
    let mut found = None;
    for (at, path) in present.iter().enumerate() {
        b.idle(Some(at) != used || off.is_some());
        let file = b.file(path);
        b.idle(false);
        b.set_role(&file, FileRole::CodexInstructions);
        if Some(at) != used {
            continue;
        }
        // Extract the first heading from the text after masking secrets.
        let hint = b.loaded(&file).and_then(|loaded| {
            let prefix = if off.is_some() {
                selected.as_ref().map(|(_, bytes)| bytes.as_slice())?
            } else {
                prefix?
            };
            let end =
                std::str::from_utf8(prefix).map_or_else(|error| error.valid_up_to(), str::len);
            let normalized = std::str::from_utf8(&prefix[..end])
                .ok()?
                .replace("\r\n", "\n")
                .replace('\r', "\n");
            let masked = loaded
                .masker()
                .masked(0..normalized.len().min(loaded.shown().len()));
            markdown::first_heading(&masked)
        });
        let name = path
            .file_name()
            .map(|n| crate::redact::mask(&n.to_string_lossy()))
            .unwrap_or_default();
        // Deduct the original size from the byte budget so display limits don't give later
        // directories extra space.
        let bytes = if off.is_none() {
            let size = usize::try_from(text::metadata_only(path).bytes).unwrap_or(usize::MAX);
            remaining.min(size)
        } else {
            0
        };
        // If only a prefix of the content was read, the full line range is unknown. The file card
        // still shows its size and content status.
        let lines = prefix
            .filter(|prefix| off.is_none() && bytes <= prefix.len())
            .map(|prefix| {
                let text = String::from_utf8_lossy(prefix)
                    .replace("\r\n", "\n")
                    .replace('\r', "\n");
                Lines {
                    from: 1,
                    to: crate::format::position::count(text.lines().count().max(1)),
                }
            });
        found = Some((
            Item {
                id: ids::id('i', &["codexInstructions", &Builder::key(path)]),
                group: Group::Plain,
                source,
                plugin: None,
                name,
                file,
                lines,
                detail: Detail::Memory(Memory {
                    off,
                    on_demand: false,
                    hint,
                    parent: None,
                    // Codex doesn't process `@` imports. It reads each file of instructions
                    // independently.
                    depth: 0,
                    uses: Vec::new(),
                    paths: Vec::new(),
                }),
            },
            bytes,
        ));
    }
    found
}
