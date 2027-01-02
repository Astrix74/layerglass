//! Fields read from a single line of a Claude Code transcript.

use std::borrow::Cow;

use serde::Deserialize;
use serde_json::value::RawValue;

/// Text that can be borrowed without copying.
#[derive(Deserialize, Default)]
pub(super) struct Text<'a>(#[serde(borrow)] pub Cow<'a, str>);

impl AsRef<str> for Text<'_> {
    /// Provides the original record text for field comparisons.
    fn as_ref(&self) -> &str {
        &self.0
    }
}

/// Fields read from one transcript line.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Row<'a> {
    #[serde(rename = "type", borrow, default)]
    pub kind: Text<'a>,
    #[serde(borrow)]
    pub subtype: Option<Text<'a>>,
    #[serde(borrow)]
    pub timestamp: Option<Text<'a>>,
    #[serde(borrow)]
    pub cwd: Option<Text<'a>>,
    #[serde(borrow)]
    pub session_id: Option<Text<'a>>,
    #[serde(borrow)]
    pub agent_id: Option<Text<'a>>,
    #[serde(borrow)]
    pub version: Option<Text<'a>>,
    #[serde(borrow)]
    pub git_branch: Option<Text<'a>>,
    #[serde(borrow)]
    pub entrypoint: Option<Text<'a>>,
    #[serde(borrow)]
    pub permission_mode: Option<Text<'a>>,
    #[serde(borrow)]
    pub effort: Option<Text<'a>>,
    #[serde(borrow)]
    pub per_turn_effort: Option<Text<'a>>,
    #[serde(rename = "totalCostUSD")]
    pub cost: Option<f64>,
    #[serde(default)]
    pub is_meta: bool,
    #[serde(default)]
    pub is_sidechain: bool,
    #[serde(default)]
    pub is_compact_summary: bool,
    #[serde(borrow)]
    pub prompt_source: Option<Text<'a>>,
    pub origin: Option<Origin>,
    #[serde(borrow)]
    pub message: Option<&'a RawValue>,
    #[serde(borrow)]
    pub attachment: Option<&'a RawValue>,
    #[serde(borrow)]
    pub tool_use_result: Option<&'a RawValue>,
    pub permission_decision: Option<Decision>,
    pub custom_title: Option<String>,
    pub thinking_duration_ms: Option<u64>,
    pub compact_metadata: Option<Compaction>,
    #[serde(borrow)]
    pub tool_denial_kind: Option<&'a RawValue>,
    #[serde(borrow)]
    pub attribution_mcp_server: Option<&'a RawValue>,
}

/// Who initiated the message.
#[derive(Deserialize)]
pub(super) struct Origin {
    pub kind: Option<String>,
}

/// Whether an operation was allowed.
#[derive(Deserialize)]
pub(super) struct Decision {
    pub decision: Option<String>,
}

/// How long context compaction took.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Compaction {
    pub duration_ms: Option<u64>,
}

/// A single message.
#[derive(Deserialize)]
pub(super) struct Message<'a> {
    #[serde(borrow)]
    pub id: Option<Text<'a>>,
    #[serde(borrow)]
    pub usage: Option<&'a RawValue>,
    #[serde(borrow)]
    pub model: Option<Text<'a>>,
    #[serde(borrow)]
    pub content: Option<&'a RawValue>,
}

/// One block in a message.
#[derive(Deserialize)]
pub(super) struct Block<'a> {
    #[serde(rename = "type", borrow, default)]
    pub kind: Text<'a>,
    #[serde(borrow)]
    pub text: Option<Text<'a>>,
    #[serde(borrow)]
    pub thinking: Option<Text<'a>>,
    #[serde(borrow)]
    pub id: Option<Text<'a>>,
    #[serde(borrow)]
    pub name: Option<Text<'a>>,
    #[serde(borrow)]
    pub input: Option<&'a RawValue>,
    #[serde(borrow)]
    pub tool_use_id: Option<Text<'a>>,
    #[serde(default)]
    pub is_error: bool,
    #[serde(borrow)]
    pub content: Option<&'a RawValue>,
}

/// Message attachments. Includes only queued user messages and loaded rules.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Attachment<'a> {
    #[serde(rename = "type", borrow, default)]
    pub kind: Text<'a>,
    #[serde(borrow)]
    pub command_mode: Option<Text<'a>>,
    pub origin: Option<Origin>,
    #[serde(borrow)]
    pub prompt: Option<&'a RawValue>,
    #[serde(borrow, default)]
    pub files: Vec<Loaded<'a>>,
}

/// One loaded rule.
#[derive(Deserialize)]
pub(super) struct Loaded<'a> {
    pub path: String,
    #[serde(borrow, default)]
    pub content: Cow<'a, str>,
}

/// Extracts blocks when the message contains a list of them. Returns an empty list for plain text.
pub(super) fn blocks(content: &RawValue) -> Vec<Block<'_>> {
    serde_json::from_str(content.get()).unwrap_or_default()
}

/// All text in the message, skipping images and other nontext blocks.
pub(super) fn plain(content: &RawValue) -> String {
    if let Ok(Text(text)) = serde_json::from_str(content.get()) {
        return text.into_owned();
    }
    let texts: Vec<_> = blocks(content).into_iter().filter_map(|b| b.text).collect();
    texts
        .iter()
        .map(AsRef::as_ref)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Server-side tools report errors as typed objects. Successful web searches return lists.
pub(super) fn server_error(block: &Block) -> Option<String> {
    /// Extracts the error type and code from a failed reply.
    #[derive(Deserialize)]
    struct Failure {
        #[serde(rename = "type")]
        kind: String,
        error_code: Option<String>,
    }
    let error: Failure = serde_json::from_str(block.content?.get()).ok()?;
    error
        .kind
        .ends_with("_tool_result_error")
        .then(|| error.error_code.unwrap_or(error.kind))
}
