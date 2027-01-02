//! Fields used from one line of a Codex record. See [`Item`] for each processed step.

use std::borrow::Cow;

use serde::Deserialize;
use serde_json::value::RawValue;

use super::content::Item;
use super::legacy::{self, History};

/// Text that can be borrowed without copying.
#[derive(Deserialize, Default)]
pub(super) struct Text<'a>(#[serde(borrow)] pub Cow<'a, str>);

impl AsRef<str> for Text<'_> {
    /// Provides the original event text for field comparisons.
    fn as_ref(&self) -> &str {
        &self.0
    }
}

/// One record line.
#[derive(Deserialize)]
pub(super) struct Row<'a> {
    #[serde(rename = "type", borrow, default)]
    pub kind: Text<'a>,
    #[serde(borrow)]
    pub timestamp: Option<Text<'a>>,
    pub ordinal: Option<u64>,
    #[serde(borrow)]
    pub payload: Option<&'a RawValue>,
}

/// Session metadata from the first line.
#[derive(Deserialize)]
pub(super) struct Meta {
    pub id: String,
    pub cwd: String,
    pub cli_version: Option<String>,
    #[serde(default)]
    pub history_mode: History,
    pub model_provider: Option<String>,
    pub originator: Option<String>,
    pub source: Option<serde_json::Value>,
    pub forked_from_ordinal_exclusive: Option<u64>,
    pub parent_thread_id: Option<String>,
    pub thread_source: Option<String>,
    pub agent_nickname: Option<String>,
    pub git: Option<Git>,
    pub subagent_history_start_ordinal: Option<u64>,
}

/// The branch at the start of the session.
#[derive(Deserialize)]
pub(super) struct Git {
    pub branch: Option<String>,
    pub repository_url: Option<String>,
    pub commit_hash: Option<String>,
}

/// The model in use at the start of a turn.
#[derive(Deserialize)]
pub(super) struct Turn {
    pub model: Option<String>,
    #[serde(alias = "reasoning_effort")]
    pub effort: Option<String>,
    pub approval_policy: Option<serde_json::Value>,
    pub permission_profile: Option<serde_json::Value>,
    pub sandbox_policy: Option<serde_json::Value>,
}

/// Environment information, including the loaded `AGENTS.md`.
#[derive(Deserialize)]
pub(super) struct World {
    #[serde(default)]
    pub state: State,
}

/// Extracts only rules from the environment information.
#[derive(Deserialize, Default)]
pub(super) struct State {
    pub agents_md: Option<Instructions>,
}

/// The combined contents of all `AGENTS.md` files from the repository root to the current
/// directory.
#[derive(Deserialize)]
pub(super) struct Instructions {
    pub directory: Option<String>,
    pub text: String,
}

/// A processed Codex record.
#[derive(Deserialize)]
pub(super) struct Event<'a> {
    #[serde(rename = "type", borrow, default)]
    pub kind: Text<'a>,
    pub turn_id: Option<String>,
    pub call_id: Option<String>,
    #[serde(borrow)]
    pub item: Option<&'a RawValue>,
    pub started_at_ms: Option<i64>,
    #[serde(alias = "occurred_at_ms")]
    pub completed_at_ms: Option<i64>,
    pub message: Option<String>,
    pub error: Option<Failure>,
    #[serde(borrow)]
    pub info: Option<&'a RawValue>,
}

/// The service error description.
#[derive(Deserialize)]
pub(super) struct Failure {
    pub message: Option<String>,
}

/// The processed content of one line.
pub(super) fn item(line: &str) -> Option<Item> {
    let row: Row = serde_json::from_str(line).ok()?;
    let payload = row.payload?.get();
    let event: Event = serde_json::from_str(payload).ok()?;
    if let Some(raw) = event.item {
        serde_json::from_str(raw.get()).ok()
    } else {
        legacy::item(&event, payload)
    }
}

impl Event<'_> {
    /// Uses the completion event's time as the end of the step. If the start time is missing,
    /// subtracts the duration the tool reports to recover it.
    pub(super) fn timing(
        &self,
        when: Option<i64>,
        took: Option<u64>,
    ) -> (Option<i64>, Option<u64>) {
        if let (Some(start), Some(end)) = (self.started_at_ms, self.completed_at_ms)
            && let Some(duration) = end.checked_sub(start).and_then(|n| u64::try_from(n).ok())
        {
            return (Some(start), Some(duration));
        }
        if self.started_at_ms.is_none()
            && let Some(end) = self.completed_at_ms.or(when)
        {
            let start = took.and_then(|n| end.checked_sub(i64::try_from(n).ok()?));
            return (Some(start.unwrap_or(end)), took);
        }
        (self.started_at_ms.or(when), took)
    }
}
