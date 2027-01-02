//! Search inputs and outputs, including parsed queries, individual results, and results grouped for
//! display. `search/` computes these results and `scan/` finds matching lines in files. The results
//! go to the app interface and a future command line for agents. See `model/mod.rs` for the
//! attributes on these types.

use serde::Serialize;

use super::{KindId, ToolId};

/// The interface language. Search results use it for kind names and mark matches in those localized
/// names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum Language {
    En,
    Zh,
}

/// A parsed query. Tool and kind names can narrow the search. For example, `mcp linear` looks for
/// linear among MCP servers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Query {
    /// Terms normalized by `search::normalized` for case and character width. Excludes terms used
    /// as filters.
    pub terms: Vec<String>,
    /// File search terms as typed, normalized later for matching. A kind filter limits the search
    /// to items and leaves this list empty.
    pub file_words: Vec<String>,
    /// Limits the search to these tools. An empty list allows all tools.
    pub tools: Vec<ToolId>,
    /// Limits the search to items of these kinds. An empty list allows all kinds.
    pub kinds: Vec<KindId>,
    /// The query contains only filters, such as `claude mcp`, so the results list every matching
    /// item.
    pub listing: bool,
}

/// What the search found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum Found {
    /// An item, such as a skill or a settings key.
    Item,
    Project,
    Kind,
    Tool,
    File,
    /// A line the core found in a file's contents.
    Line,
}

/// A match in the title, expressed as `[start, end)` in UTF-16 code units to match Swift's text
/// view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub start: u32,
    pub end: u32,
}

/// A search result and its navigation target. Unused IDs are `None`. A tool result includes a
/// project ID when the tool was found only in a previewed project.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub found: Found,
    pub tool: ToolId,
    /// The project whose page contains the result, or `None` for a tool page.
    pub project: Option<String>,
    /// The item's kind, or the kind itself for a kind result.
    pub kind: Option<KindId>,
    pub item: Option<String>,
    /// The ID of the matching file or the file containing the matching line.
    pub file: Option<String>,
    /// The line number for a match in a file, starting at 1.
    pub line: Option<u32>,
    /// The file revision actually searched for a line match. Empty for other results. The detail
    /// column uses it to validate the line number.
    pub revision: Option<String>,
    /// The display title. Items, files, and projects use their names, kinds use their localized
    /// names, and lines use their text.
    pub title: String,
    /// The relevance score. Higher scores appear first.
    pub score: f64,
    pub hits: Vec<Hit>,
}

/// The label for a result group. The best match gets its own group at the top.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum GroupLabel {
    /// The best match, shown only if its score is high enough.
    Best,
    Project,
    Item,
    Kind,
    File,
    Line,
    Tool,
}

/// A group of results for display, limited to a few entries.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct ResultGroup {
    pub label: GroupLabel,
    pub results: Vec<SearchResult>,
}

/// A line containing every search term, with secrets masked.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct TextHit {
    pub file: String,
    /// The revision actually searched. Opening the result highlights the line only in that same
    /// revision.
    pub revision: String,
    /// The line number, starting at 1.
    pub line: u32,
    /// The matching line. Long lines include only the text around the matching terms.
    pub text: String,
}

/// Matches from this search and whether the search found any stale sources.
#[derive(Debug, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct TextSearch {
    /// Text matches from the file revisions recorded in the report.
    pub hits: Vec<TextHit>,
    /// At least one file changed after the report was generated, so the interface can request a
    /// refresh.
    pub changed_files: bool,
}
