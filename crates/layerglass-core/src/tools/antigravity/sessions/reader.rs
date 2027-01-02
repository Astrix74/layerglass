//! Each planning step can include a reply, reasoning, and multiple tool calls. Later steps supply
//! the results. See
//! <https://github.com/tether-org-ai/tether-ai/blob/007f6822d4cdab3cc83d795f48a737cb612c16bd/docs/formats/antigravity.md>.

use super::tools;
use crate::model::{Speaker, StepKind, StepStatus};
use crate::sessions::{
    Decoder, Index, Span,
    message::{prose, string, tokens},
    speaker, time,
};
use serde_json::Value;

/// Tool results may lack call IDs. Matches by tool name first and pairs calls with the same name in
/// order of appearance.
#[derive(Default)]
pub(super) struct Reader {
    pub child: bool,
    pub pending: Vec<(usize, Option<crate::sessions::index::Change>)>,
    pub question: bool,
}

impl Decoder for Reader {
    /// Counts only requests explicitly submitted by the user as user input.
    fn line(&mut self, line: &str, at: Span, index: &mut Index) {
        let Ok(row) = serde_json::from_str::<Value>(line) else {
            index.damaged += 1;
            return;
        };
        let time = time::parse(string(&row["created_at"]));
        index.seen(time);
        let kind = string(&row["type"]);
        match kind {
            "USER_INPUT" => {
                let value = words(&row);
                let who = match string(&row["source"]) {
                    "MODEL" | "AGENT" => Speaker::Agent,
                    "SYSTEM" => Speaker::Automatic,
                    _ if self.child => Speaker::Agent,
                    "USER" | "USER_EXPLICIT" => speaker::of(value).unwrap_or(if self.question {
                        Speaker::Answer
                    } else {
                        Speaker::User
                    }),
                    _ => Speaker::Unknown,
                };
                if who.is_user() {
                    self.question = false
                }
                index.turn(who, value, time, at)
            }
            "PLANNER_RESPONSE" => {
                index.model(string(&row["model"]), time, at);
                if let Some(input) = row["input_tokens"].as_u64() {
                    let cached = row["cache_read_tokens"].as_u64().unwrap_or_default();
                    tokens(
                        index,
                        input.saturating_sub(cached),
                        cached,
                        row["output_tokens"].as_u64().unwrap_or_default(),
                        None,
                    );
                }
                if let Some(thinking) = row["thinking"].as_str() {
                    prose(index, StepKind::Thinking, thinking, time, at, 0)
                }
                if let Some(value) = row["content"].as_str().filter(|s| !s.is_empty()) {
                    prose(index, StepKind::Reply, value, time, at, 0)
                }
                tools::calls(self, &row, time, at, index)
            }
            "ERROR_MESSAGE" => prose(
                index,
                StepKind::ServiceError,
                string(&row["error"]),
                time,
                at,
                0,
            ),
            "CONVERSATION_HISTORY" => prose(
                index,
                StepKind::Compaction,
                string(&row["content"]),
                time,
                at,
                0,
            ),
            "CHECKPOINT" | "SYSTEM" => {
                if !words(&row).is_empty() {
                    index.turn(Speaker::Automatic, words(&row), time, at)
                }
            }
            _ => {
                if !tools::finish(self, &row, time, at, index) {
                    index.unknown(kind)
                }
            }
        }
        if tools::status(&row) == StepStatus::Interrupted {
            prose(index, StepKind::Interruption, "", time, at, 0);
        }
    }
}

/// Extracts user input to keep the accompanying editor state out of search and review material.
pub(super) fn words(row: &Value) -> &str {
    let body = string(&row["content"]);
    speaker::tagged(body, "USER_REQUEST").unwrap_or(body)
}
