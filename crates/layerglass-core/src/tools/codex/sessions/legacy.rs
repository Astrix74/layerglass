//! Older Codex history records messages and actions directly in events. For the events each mode
//! retains, see
//! <https://github.com/openai/codex/blob/cc8ab2ea5654c15673ca3095fee461c88429a0c3/codex-rs/rollout/src/policy.rs#L158-L187>.

use serde::Deserialize;
use serde_json::Value;

use super::content::{Item, Question, Took, Words};
use super::records::Event;

/// When the mode is missing, uses the first event that distinguishes the formats to avoid showing
/// the same action twice.
#[derive(Default, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(super) enum History {
    Legacy,
    Paginated,
    #[default]
    #[serde(other)]
    Unknown,
}

impl History {
    /// Reads completion items even in legacy mode because only they record plans, delivered input,
    /// waits and subagent completion.
    pub(super) fn completed(&mut self, item: &Item) -> bool {
        if matches!(item, Item::Plan { .. } | Item::FunctionCallOutput { .. })
            || matches!(item, Item::Extension {kind, ..} if kind == "clock.sleep")
            || matches!(item, Item::SubAgentActivity {kind, ..} if kind == "completed")
        {
            return true;
        }
        if *self == Self::Unknown {
            *self = Self::Paginated;
        }
        *self == Self::Paginated
    }

    /// Reads standalone events only in legacy mode. Newer files already include the same content in
    /// completion items.
    pub(super) fn event(&mut self, event: &Event, payload: &str) -> Option<Item> {
        if *self == Self::Paginated {
            return None;
        }
        let item = item(event, payload)?;
        *self = Self::Legacy;
        Some(item)
    }
}

/// Uses the same conversion rules for indexing, searching and expanding content.
pub(super) fn item(event: &Event, payload: &str) -> Option<Item> {
    match event.kind.as_ref() {
        "user_message" | "agent_message" => {
            let content = vec![Words {
                text: event.message.clone()?,
            }];
            if event.kind.as_ref() == "user_message" {
                return Some(Item::UserMessage { content });
            }
            Some(Item::AgentMessage {
                content,
                questions: questions(payload).ok().flatten(),
            })
        }
        "agent_reasoning" | "agent_reasoning_raw_content" => {
            let words: Words = serde_json::from_str(payload).ok()?;
            Some(Item::Reasoning {
                summary_text: vec![words.text],
                raw_content: vec![],
            })
        }
        "exec_command_end"
        | "patch_apply_end"
        | "web_search_end"
        | "image_generation_end"
        | "sub_agent_activity"
        | "context_compacted" => serde_json::from_str(payload).ok(),
        "mcp_tool_call_end" => mcp(payload),
        _ => None,
    }
}

/// Extracts the questions that the agent asks along with its message.
fn questions(payload: &str) -> serde_json::Result<Option<Vec<Question>>> {
    /// A message with questions.
    #[derive(Deserialize)]
    struct Asked {
        questions: Option<Vec<Question>>,
    }
    serde_json::from_str::<Asked>(payload).map(|asked| asked.questions)
}

/// Checks that no questions get lost from a message. Its text stays readable either way.
pub(super) fn readable_questions(event: &Event, payload: &str) -> bool {
    event.kind.as_ref() != "agent_message" || questions(payload).is_ok()
}

/// Legacy MCP results store the service and arguments in `invocation` and errors in `result.Err`.
fn mcp(payload: &str) -> Option<Item> {
    /// Extracts the server, tool name and arguments from a legacy MCP call.
    #[derive(Deserialize)]
    struct Invocation {
        server: String,
        tool: String,
        arguments: Option<Value>,
    }
    /// Matches a legacy MCP invocation to its duration and result.
    #[derive(Deserialize)]
    struct Call {
        invocation: Invocation,
        duration: Option<Took>,
        result: Value,
    }
    let call: Call = serde_json::from_str(payload).ok()?;
    let failed = call.result.get("Err").is_some()
        || call.result.pointer("/Ok/isError").and_then(Value::as_bool) == Some(true);
    Some(Item::McpToolCall {
        server: call.invocation.server,
        tool: call.invocation.tool,
        arguments: call.invocation.arguments,
        status: if failed { "failed" } else { "completed" }.into(),
        result: Some(call.result),
        error: None,
        duration: call.duration,
    })
}
