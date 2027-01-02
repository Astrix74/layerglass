//! Layerglass tracks byte offsets in JSON, JSONC, JSON5, TOML, and YAML to locate keys by line. It
//! also reads Markdown front matter, the first heading, `@` imports, and links. The scan and tool
//! readers use these parsers.

/// Parses JSON, JSONC, and JSON5 into a tree that records each value's position. Reports a location
/// and reason code on error.
pub(crate) mod json;
/// Reads Markdown front matter, the first heading, `@` imports, and links, skipping code.
pub(crate) mod markdown;
/// Describes allowed configuration values with a table of field shapes and locates the first
/// mismatch.
pub(crate) mod shape;
/// Parses Codex TOML into the same tree as JSON so downstream code can handle both formats alike.
pub(crate) mod toml;
/// Reads the `meta` block at the start of a workflow script as text without running the script.
pub(crate) mod workflow_meta;

/// Parses YAML files and Markdown front matter into a common tree with source ranges.
pub(crate) mod yaml;

/// Tokenizes file contents for syntax highlighting so the interface knows which spans are keys,
/// strings, comments, or other tokens.
pub(crate) mod highlight;
/// Converts positions and lengths to the numbers used in reports.
pub(crate) mod position;
