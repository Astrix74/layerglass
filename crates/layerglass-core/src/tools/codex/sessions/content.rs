//! Maps each kind of content Codex has processed to a timeline category and title.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::Deserialize;
use serde_json::Value;

use super::super::command::full;
use crate::model::StepKind;

/// An item in `item_completed`, named after the record's `type`.
#[derive(Deserialize)]
#[serde(tag = "type")]
pub(super) enum Item {
    UserMessage {
        #[serde(default)]
        content: Vec<Words>,
    },
    AgentMessage {
        #[serde(default)]
        content: Vec<Words>,
    },
    /// Reasoning. Most of the text is encrypted, so content appears here only when a summary or the
    /// original text is available.
    Reasoning {
        #[serde(default)]
        summary_text: Vec<String>,
        #[serde(default)]
        raw_content: Vec<String>,
    },
    #[serde(alias = "exec_command_end")]
    CommandExecution {
        #[serde(default)]
        command: Vec<String>,
        #[serde(default)]
        parsed_cmd: Vec<Parsed>,
        #[serde(default)]
        status: String,
        aggregated_output: Option<String>,
        exit_code: Option<i32>,
        duration: Option<Took>,
    },
    #[serde(alias = "patch_apply_end")]
    FileChange {
        #[serde(default)]
        changes: BTreeMap<String, Changed>,
        status: Option<String>,
        success: Option<bool>,
        stdout: Option<String>,
        stderr: Option<String>,
    },
    McpToolCall {
        #[serde(default)]
        server: String,
        #[serde(default)]
        tool: String,
        arguments: Option<Value>,
        #[serde(default)]
        status: String,
        result: Option<Value>,
        error: Option<Value>,
        duration: Option<Took>,
    },
    /// Web search hosted by the model service.
    #[serde(alias = "web_search_end")]
    WebSearch {
        query: Option<String>,
        action: Option<Action>,
        results: Option<Value>,
    },
    /// A local tool extension. The namespace distinguishes web search, waiting and image
    /// generation.
    Extension {
        #[serde(default)]
        kind: String,
        query: Option<String>,
        action: Option<Action>,
        results: Option<Value>,
    },
    ImageView {
        #[serde(default)]
        path: String,
    },
    #[serde(alias = "sub_agent_activity")]
    SubAgentActivity {
        #[serde(default)]
        kind: String,
        #[serde(default)]
        agent_thread_id: String,
        #[serde(default)]
        agent_path: String,
    },
    #[serde(alias = "context_compacted")]
    ContextCompaction {},
}

/// Part of a message. Images have no text.
#[derive(Deserialize)]
pub(super) struct Words {
    #[serde(default)]
    pub text: String,
}

/// How Codex interprets a command, such as one that only reads files.
#[derive(Deserialize)]
pub(super) struct Parsed {
    #[serde(rename = "type", default)]
    kind: String,
    pub path: Option<PathBuf>,
}

/// Elapsed time.
#[derive(Deserialize)]
pub(super) struct Took {
    secs: u64,
    nanos: u32,
}

/// A change to one file.
#[derive(Deserialize)]
pub(super) struct Changed {
    /// Either `add`, `update` or `delete`.
    #[serde(rename = "type", default)]
    pub kind: String,
    pub content: Option<String>,
    pub unified_diff: Option<String>,
    pub move_path: Option<String>,
}

/// A web action.
#[derive(Deserialize)]
pub(super) struct Action {
    query: Option<String>,
    queries: Option<Vec<String>>,
    url: Option<String>,
    pattern: Option<String>,
}

impl Item {
    /// The kind of step. Codex uses commands to read files and search. It has already checked
    /// whether the command does anything else.
    pub(super) fn step_kind(&self) -> StepKind {
        match self {
            Self::UserMessage { .. } | Self::AgentMessage { .. } => StepKind::Reply,
            Self::Reasoning { .. } => StepKind::Thinking,
            Self::CommandExecution { parsed_cmd, .. } => {
                let all = |kinds: &[&str]| {
                    !parsed_cmd.is_empty()
                        && parsed_cmd.iter().all(|p| kinds.contains(&p.kind.as_str()))
                };
                if all(&["read"]) {
                    StepKind::Read
                } else if all(&["read", "search", "list_files"]) {
                    StepKind::Search
                } else {
                    StepKind::Command
                }
            }
            Self::FileChange { .. } => StepKind::Edit,
            Self::McpToolCall { .. } => StepKind::Mcp,
            Self::WebSearch { .. } => StepKind::Web,
            Self::Extension { kind, .. } if kind == "web.search" => StepKind::Web,
            Self::Extension { .. } => StepKind::Other,
            Self::ImageView { .. } => StepKind::Read,
            Self::SubAgentActivity { .. } => StepKind::Subagent,
            Self::ContextCompaction {} => StepKind::Compaction,
        }
    }

    /// The text of a message, reasoning step or reply.
    pub(super) fn words(&self) -> String {
        let join = |parts: &[Words]| {
            let texts = parts.iter().map(|p| p.text.as_str());
            texts
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
        };
        match self {
            Self::UserMessage { content } | Self::AgentMessage { content } => join(content),
            Self::Reasoning {
                summary_text,
                raw_content,
            } => {
                let shown = if raw_content.is_empty() {
                    summary_text
                } else {
                    raw_content
                };
                shown.join("\n\n")
            }
            _ => String::new(),
        }
    }

    /// The title on the timeline.
    pub(super) fn title(&self) -> String {
        match self {
            Self::CommandExecution { command, .. } => {
                super::shell::title(&full(command), self.step_kind())
            }
            Self::FileChange { changes, .. } => changes.keys().next().cloned().unwrap_or_default(),
            Self::McpToolCall { server, tool, .. } => format!("{server} · {tool}"),
            Self::Extension { kind, .. } if kind != "web.search" => kind.clone(),
            Self::WebSearch { query, action, .. } | Self::Extension { query, action, .. } => {
                let action = action.as_ref();
                query
                    .clone()
                    .or_else(|| action?.query.clone())
                    .or_else(|| Some(action?.queries.as_ref()?.join(" · ")))
                    .or_else(|| action?.url.clone())
                    .or_else(|| action?.pattern.clone())
                    .unwrap_or_default()
            }
            Self::ImageView { path } => path.clone(),
            _ => self.words(),
        }
    }

    /// The tool name. Codex commands and edits have no separate name.
    pub(super) fn tool(&self) -> String {
        match self {
            Self::McpToolCall { tool, .. } => tool.clone(),
            Self::Extension { kind, .. } => kind.clone(),
            _ => String::new(),
        }
    }

    /// The recorded result.
    pub(super) fn status(&self) -> &str {
        match self {
            Self::CommandExecution { status, .. } | Self::McpToolCall { status, .. } => status,
            Self::FileChange {
                status, success, ..
            } => status.as_deref().unwrap_or(if *success == Some(false) {
                "failed"
            } else {
                ""
            }),
            _ => "",
        }
    }

    /// The command exit code explicitly given in the record.
    pub(super) fn exit_code(&self) -> Option<i32> {
        match self {
            Self::CommandExecution { exit_code, .. } => *exit_code,
            _ => None,
        }
    }

    /// Duration in milliseconds as measured by the tool.
    pub(super) fn duration(&self) -> Option<u64> {
        match self {
            Self::CommandExecution { duration, .. } | Self::McpToolCall { duration, .. } => {
                duration.as_ref().map(|took| {
                    took.secs
                        .saturating_mul(1_000)
                        .saturating_add(u64::from(took.nanos / 1_000_000))
                })
            }
            _ => None,
        }
    }

    /// Skips declined changes. Counts completed changes and those without a status unless `success`
    /// is false. Other statuses, including failures, require explicit success.
    pub(super) fn changes(&self) -> impl Iterator<Item = (&String, &Changed)> {
        let changes = match self {
            Self::FileChange {
                changes, success, ..
            } if match self.status() {
                "declined" => false,
                "completed" | "" => *success != Some(false),
                _ => *success == Some(true),
            } =>
            {
                Some(changes)
            }
            _ => None,
        };
        changes.into_iter().flatten()
    }

    /// Whether expanding the step reveals any content.
    pub(super) fn has_content(&self) -> bool {
        match self {
            Self::AgentMessage { .. } | Self::Reasoning { .. } => !self.words().trim().is_empty(),
            Self::CommandExecution { .. } | Self::FileChange { .. } | Self::McpToolCall { .. } => {
                true
            }
            Self::Extension { results, .. } | Self::WebSearch { results, .. } => results.is_some(),
            _ => false,
        }
    }
}

/// The name to use for unrecognized content.
pub(super) fn kind(item: &str) -> String {
    /// Extracts the record's type name for use as a summary when details are missing.
    #[derive(Deserialize)]
    struct Kind {
        #[serde(rename = "type")]
        kind: String,
    }
    serde_json::from_str::<Kind>(item).map_or_else(|_| "item".into(), |found| found.kind)
}
