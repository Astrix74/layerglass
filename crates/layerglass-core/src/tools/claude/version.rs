//! Reads the Claude Code version from its installation without ever running it, even with
//! `--version`.
//!
//! `discover` in `tools/claude/mod.rs` calls `version`. The adapter can update the heading from
//! installation records before `tool` copies its version into `Tool.version`. Shared readers live
//! in `sources/versions.rs` and `sources/npm_globals.rs`.
//!
//! Official documentation: <https://code.claude.com/docs/en/setup> (installation methods).

use crate::fs::paths::Roots;
use crate::sources::{npm_globals, versions};

/// Reads the Claude Code version. `roots` supplies the home and system root directories, which are
/// temporary directories in tests. Checks the official installer, Homebrew, and npm in order.
/// Returns the first version it can read, or `None` if none is readable.
pub(crate) fn version(roots: &Roots) -> Option<String> {
    let launcher = roots.home.join(".local/bin/claude");
    // Try both documented Homebrew casks, then npm if neither yields a version.
    versions::from_installer(roots, "claude", &launcher)
        .map(|(_, version)| version)
        .or_else(|| versions::from_homebrew(roots, &["claude-code", "claude-code@latest"]))
        .or_else(|| npm_globals::version(roots, "@anthropic-ai/claude-code"))
}
