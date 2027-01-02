//! The contents of an instruction file (CLAUDE.md, a rule, or Codex's AGENTS.md), stored in the
//! report item's `detail`.
//!
//! Claude Code's `tools/claude/memory/` and Codex's `tools/codex/instructions.rs` populate this
//! type for display in the detail column. See `model/mod.rs` for the attributes on these types.

use serde::Serialize;

use super::{Source, Use};

/// An instruction file, such as CLAUDE.md, a file it imports, a rule, or Codex's AGENTS.md.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Memory {
    /// When this file's contents aren't loaded, gives the reason that can be established from file
    /// settings.
    pub off: Option<MemoryOff>,
    /// Whether the effective entry point for this file loads on demand. The import depth limit
    /// still applies to a child even if another, longer startup chain loads its parent.
    pub on_demand: bool,
    /// The file's first heading, displayed beside its name, or `None` if it has no heading.
    pub hint: Option<String>,
    /// The ID of the item that imports this file, or `None` if the file wasn't imported.
    pub parent: Option<String>,
    /// Import depth is 0 for a file that isn't imported, 1 for its direct imports, and so on. The
    /// reader calculates it for indentation in the CLAUDE.md list.
    pub depth: u32,
    /// The file's `@` imports and Markdown links in source order.
    pub uses: Vec<Use>,
    /// The rule's `paths` as written. Claude Code waits for a matching file only if the list
    /// contains a pattern other than `**`.
    pub paths: Vec<String>,
}

impl Memory {
    /// Determines when top-level instructions load. Path-specific rules and auto memory topic files
    /// load on demand. Imported files follow the timing of their importer. See "Path-specific
    /// rules" and "Auto memory" in the Claude Code memory documentation.
    pub(crate) fn starts_on_demand(source: Source, name: &str, paths: &[String]) -> bool {
        const MEMORY_INDEX: &str = "MEMORY.md";
        Self::path_scoped(paths) || (source == Source::AutoMemory && name != MEMORY_INDEX)
    }

    /// At startup, Claude Code 2.1.345 loads rules that list only the double-asterisk pattern. If
    /// the list contains any other pattern, the rule waits for a matching path. The original
    /// declaration remains available in the detail view. The managed-only policy also uses this
    /// check to select on-demand entry points.
    pub(crate) fn path_scoped(paths: &[String]) -> bool {
        paths.iter().any(|pattern| pattern != "**")
    }
}

/// Why instructions or auto memory are disabled, as determined from the current configuration files
/// and each tool's official memory and AGENTS.md documentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum MemoryOff {
    /// `autoMemoryEnabled` or an environment variable declared in a file disables auto memory.
    Disabled,
    /// `claudeMdExcludes` matches the original path or the symbolic link target.
    Excluded,
    /// A project import resolves outside the working directory and no valid boolean approval record
    /// was found for this project.
    ExternalApproval,
    /// The current project explicitly records false for external import approval. This means
    /// external imports aren't approved, but it doesn't prove that the user rejected them.
    ExternalApprovalFalse,
    /// Even with approval, a rule linked outside the working directory can't specify `paths`.
    ExternalRulePaths,
    /// The current `instructionFiles` mode doesn't select this kind of instruction file.
    InstructionMode,
    /// Versions before Claude Code 2.1.277 can still import AGENTS.md explicitly through CLAUDE.md.
    UnsupportedVersion,
    /// `blockReadsOutsideWorkingDirectories` prevents loading the auto memory directory selected by
    /// the repository settings.
    RestrictedDirectory,
    /// The current Codex project is explicitly marked as untrusted, so Codex skips project
    /// instructions.
    Untrusted,
    /// Codex's `project_doc_max_bytes` limit leaves no bytes available to read from this file.
    ByteLimit,
}
