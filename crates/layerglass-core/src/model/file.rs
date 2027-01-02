//! Files read during a scan, including basic metadata, reasons JSON or TOML couldn't be parsed,
//! marks in the full file view, and syntax highlighting.
//!
//! When registering a file, `reading/registration.rs` populates `FileMeta` and stores it in
//! `Report.files`. When the user opens the file, `Scan::read_file` rereads the registered source
//! and returns a `FileView`. See `model/mod.rs` for the attributes on these types.

use serde::Serialize;

use super::{Bilingual, FileOrigin, KindId};

/// The language used to choose a syntax highlighter. `sources/text.rs` infers it from the extension
/// unless the source supplies a language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum Lang {
    /// Markdown: `.md`, `.markdown` and `.mdc`.
    Markdown,
    Json,
    /// JSON that allows comments and trailing commas.
    Jsonc,
    Json5,
    Toml,
    /// YAML: `.yaml` and `.yml`.
    Yaml,
    /// Shell scripts with a `.sh`, `.bash`, or `.zsh` extension.
    Shell,
    /// JavaScript and TypeScript files with a `.js`, `.mjs`, `.cjs`, `.ts`, or `.mts` extension.
    Javascript,
    Python,
    Text,
}

/// Whether the file can be opened as text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum FileState {
    Text,
    /// The file exceeds the configuration parsing budget. The detail column can still show plain
    /// text in sections.
    TooLarge,
    /// A non-text file. Only the name and size are shown.
    Binary,
    /// Native credentials explicitly registered in the settings directory. The detail view masks
    /// them by default and reveals them only on explicit request for the current file.
    PrivateText,
    /// A secret or credential store reached through another reference. Only its name is listed.
    Sensitive,
    /// A directory or entry used for configuration discovery couldn't be checked. Health identifies
    /// the affected scope.
    UncheckedDirectory,
    /// The file can't be read because it isn't a regular file or can't be opened.
    Unreadable,
    /// The bytes were read but can't be decoded as a configuration plist.
    InvalidPlist,
    /// The retrieved preference string can't be decoded as configuration text.
    InvalidPreference,
}

/// The role a file plays in its tool. Covers files that get their own cards, such as settings
/// files, and Codex's AGENTS.md. The full file view uses the role to decide what to mark on each
/// line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum FileRole {
    /// The tool directory's `settings.json`, with personal settings that apply to all projects.
    UserSettings,
    /// Administrator-supplied `managed-settings.json` or a file in `managed-settings.d/`.
    ManagedSettings,
    /// The `~/.claude.json` file maintained by Claude Code itself. The documentation lists several
    /// keys that can be set here.
    GlobalConfig,
    /// `keybindings.json`.
    Keybindings,
    /// The project's `.claude/settings.json`.
    ProjectSettings,
    /// The project's `.claude/settings.local.json`.
    LocalSettings,
    /// The Codex directory's `config.toml`, with personal settings that apply to all projects.
    CodexConfig,
    /// The adjacent `<name>.config.toml`, used only when Codex starts with `--profile <name>`.
    CodexProfile,
    /// The project's `.codex/config.toml`.
    CodexProjectConfig,
    /// Machine defaults in `/etc/codex/config.toml`, with lower priority than personal settings.
    CodexSystemConfig,
    /// Legacy administrator configuration or managed Codex system preferences that take precedence
    /// over project and personal configuration.
    CodexManagedConfig,
    /// Administrator-enforced requirements in `/etc/codex/requirements.toml`.
    CodexRequirements,
    /// Codex reads `AGENTS.md` literally. An `@` in it doesn't import anything. See
    /// <https://learn.chatgpt.com/docs/agent-configuration/agents-md>.
    CodexInstructions,
}

/// A file listed by its metadata without its contents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct FileMeta {
    /// The stable source ID. Regular files derive it from the path. Parsed plist views and
    /// preference keys include their respective source identities.
    pub id: String,
    /// The ID of the underlying source, derived from the canonical path for disk files or the
    /// domain and key for preferences. Two tools reading the same file through different links get
    /// the same ID. The rules use it to identify shared sources (`rules/shared.rs`).
    pub real: String,
    /// The displayed location. Disk files use abbreviated paths and preferences use the actual
    /// domain and key.
    pub path: String,
    pub name: String,
    /// Whether the contents come from the original file on disk, a parsed plist, or a system
    /// preference. Determines how to describe the contents and positions.
    pub origin: FileOrigin,
    /// The language of the contents. The extension determines it for regular files. Plists use JSON
    /// and preferences use TOML.
    pub lang: Lang,
    /// Whether the file can be opened as text.
    pub state: FileState,
    /// The line count, or 0 for non-text files and files whose contents are read only when opened.
    pub lines: u32,
    pub bytes: u32,
    /// The number of masked values.
    pub secrets: u32,
    /// The final destination as displayed if the path is a symbolic link.
    pub link_to: Option<String>,
    /// The revision of the text read during this scan. The report can reveal masked values only if
    /// the revision still matches.
    pub revision: String,
    /// The file's role for the tool, or `None` if none of these roles applies.
    pub role: Option<FileRole>,
    pub error: Option<ParseError>,
    /// Definitions that couldn't be created because of structural or type errors.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub definition_issues: Vec<super::FileDefinitionDiagnostic>,
}

/// The position and cause of a syntax error, without any text from the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct ParseError {
    /// The line number, counting from 1.
    pub line: u32,
    /// The column number, counting UTF-16 code units from 1.
    pub column: u32,
    pub code: ParseErrorCode,
}

/// The cause of the error. The interface provides a sentence in English and Chinese for each cause.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum ParseErrorCode {
    /// The TOML file can't be parsed. The parser's messages are in English only, so the interface
    /// shows just the error location.
    TomlSyntax,
    /// The YAML file or Markdown front matter contains invalid YAML syntax.
    YamlSyntax,
    /// YAML references form a cycle or their expanded contents exceed the read budget.
    YamlAliasLimit,
    /// No value remains after skipping whitespace and permitted comments.
    Empty,
    /// An invisible byte order mark (BOM) precedes the first character.
    ByteOrderMark,
    /// A value should start here. It can be an object, array, string, number, `true`, `false`, or
    /// `null`.
    ExpectedValue,
    /// Expected a double-quoted key. JSON5 also accepts single quotes and identifiers.
    ExpectedKey,
    ExpectedColon,
    /// The parser expects a comma between members or `}` to end the object.
    ExpectedCommaOrBrace,
    /// The parser expects a comma between values or `]` to end the array.
    ExpectedCommaOrBracket,
    /// An extra comma appears before `}` or `]`.
    TrailingComma,
    /// The file contains a comment, which strict JSON doesn't allow.
    Comment,
    UnclosedComment,
    UnclosedString,
    BadEscape,
    /// A string contains an unescaped tab or other control character.
    ControlCharacter,
    BadNumber,
    /// Additional content follows the end of the value.
    ExtraText,
    /// Arrays and objects are nested too deeply to parse.
    TooDeep,
}

impl ParseErrorCode {
    /// Checks whether a resource limit stopped the parser before it could establish a syntax error
    /// in the file itself.
    pub(crate) fn is_limit(self) -> bool {
        matches!(self, Self::TooDeep | Self::YamlAliasLimit)
    }
}

/// The kind of mark in the full file view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum MarkKind {
    /// A masked value. `secret` is its index in the file.
    Secret,
    /// An `@` import pointing to an existing file.
    Import,
    /// A Markdown link pointing to an existing file.
    Link,
    /// A link to a folder, which can't be opened as a file.
    Folder,
    /// The target is missing or is a network location.
    Missing,
    /// A key in a settings file. `note` holds its description from the documentation and `item`
    /// identifies the corresponding row, if any.
    Key,
    /// An item defined in this file and listed under a kind, such as a hook. `defines` identifies
    /// the kind and `item` identifies the row.
    Defines,
    /// The location of a parse error in the current text.
    Error,
}

/// A mark on a span within one line. Positions count UTF-16 code units, as editors and Swift text
/// views do.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Mark {
    /// The line number, counting from 1.
    pub line: u32,
    /// The starting position within the line, counting from 0.
    pub start: u32,
    /// The exclusive end position within the line.
    pub end: u32,
    pub kind: MarkKind,
    /// The masked value's index in the file, counting from 0, used to reveal it. Other marks have
    /// `None`.
    pub secret: Option<u32>,
    /// The path of a settings key or the action of a keyboard shortcut. Present only on key marks.
    pub key: Option<String>,
    /// The key's description from the documentation, or `None` if the key isn't listed.
    pub note: Option<Bilingual>,
    /// The kind of item defined here.
    pub defines: Option<KindId>,
    /// The ID of the item opened by clicking the mark.
    pub item: Option<String>,
    pub file: Option<String>,
}

/// A file's text, read on demand with secrets masked.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct FileView {
    pub id: String,
    /// Changes whenever the file's text changes. A request to reveal a secret must include this
    /// revision to avoid showing a value against a different version of the file.
    pub revision: String,
    /// Whether the file can be opened as text.
    pub state: FileState,
    /// The text with secrets masked and the final newline removed. Empty unless `state` is `text`.
    pub text: String,
    pub marks: Vec<Mark>,
    /// Syntax highlighting spans identifying keys, strings, comments, and other tokens. The core
    /// tokenizes the text after masking secrets so positions match `text`. Plain text files and
    /// files that can't be opened as text have no syntax highlighting.
    pub tokens: Vec<Token>,
}

/// The kind of a syntax highlighting span. The interface uses it to choose the span's color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum TokenKind {
    /// A Markdown heading from the opening `#` through the last character on the line.
    Heading,
    /// Bold Markdown text including the surrounding `**` or `__`.
    Strong,
    /// Italic Markdown text including the surrounding `*` or `_`.
    Emphasis,
    /// A key in a JSON object, TOML, YAML, or Markdown front matter, a TOML table header, or a
    /// JavaScript or Python property name.
    Key,
    /// A language keyword or a literal such as `true`, `false`, `null`, or `None`.
    Keyword,
    /// A number. TOML dates and times also count as numbers.
    Number,
    String,
    /// A comment. Markdown front matter delimiters (`---` or `...`) and horizontal rules also use
    /// the comment color.
    Comment,
    /// A Markdown link destination or a URL written directly in the body.
    Link,
}

/// A syntax highlighting span. As with `Mark`, positions refer to the text after masking secrets
/// and columns count UTF-16 code units. Each span stays within one line. Spans on the same line are
/// sorted by column and never overlap.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Token {
    /// The line number, counting from 1.
    pub line: u32,
    /// The starting position within the line, counting from 0.
    pub start: u32,
    /// The exclusive end position within the line.
    pub end: u32,
    pub kind: TokenKind,
}

/// A zero-based page of local text for the detail column. Page boundaries align with UTF-8
/// character boundaries.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct FilePage {
    /// The redacted source path.
    pub path: String,
    pub index: u64,
    /// The total number of sections. Even an empty file has one.
    pub count: u64,
    /// The text this section can display. The call returns original text only at the user's
    /// explicit request.
    pub text: String,
    /// For unrevealed text, this is true if the file is private or the page contains a mask. A mask
    /// can cover part or all of the page.
    pub masked: bool,
}
