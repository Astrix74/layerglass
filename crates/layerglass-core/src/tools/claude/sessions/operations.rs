//! Pairs Claude Code replies with tool calls and adds results to the corresponding steps.

use super::{
    content,
    reader::{denied, refusal},
    records::{Block, Message, Row, blocks, plain, server_error},
    tools::{self, ToolUse},
    usage::Replies,
};
use crate::model::{Speaker, StepKind, StepStatus, UsedKind};
use crate::sessions::{
    Index, Span, Step,
    facts::{json, mcp},
    index::remember,
    message::elapsed,
};

/// Agent messages contain reasoning, replies, and tool calls, with one step per block.
pub(super) fn assistant(
    row: &Row,
    when: Option<i64>,
    at: Span,
    index: &mut Index,
    replies: &mut Replies,
) {
    let Some(message) = row
        .message
        .and_then(|m| serde_json::from_str::<Message>(m.get()).ok())
    else {
        return;
    };
    // Messages added by the program carry the `<synthetic>` marker. They don't indicate a model
    // switch.
    if !message.model.as_ref().is_some_and(|m| m.0.starts_with('<')) {
        if let Some(model) = &message.model {
            index.model(&model.0, when, at);
        }
        if let Some(effort) = row.per_turn_effort.as_ref().or(row.effort.as_ref()) {
            remember(&mut index.info.efforts, &effort.0);
        }
        replies.note(&message, index);
    }
    for (position, block) in message
        .content
        .map(blocks)
        .unwrap_or_default()
        .into_iter()
        .enumerate()
    {
        match block.kind.as_ref() {
            "thinking" | "redacted_thinking" => {
                let text = block.thinking.unwrap_or_default();
                let mut step = Step::new(StepKind::Thinking, &text.0, when, at);
                step.block = position;
                step.has_content = !text.0.trim().is_empty();
                step.duration = row.thinking_duration_ms;
                index.step(step);
            }
            "text" => {
                let text = block.text.unwrap_or_default();
                if !text.0.trim().is_empty() {
                    let mut step = Step::new(StepKind::Reply, &text.0, when, at);
                    step.block = position;
                    step.has_content = true;
                    index.step(step);
                }
            }
            "tool_use" | "server_tool_use" => {
                let ToolUse { kind, title } = tools::describe(&block);
                let mut step = Step::new(kind, &title, when, at);
                step.block = position;
                step.tool = block.name.unwrap_or_default().0.into();
                match step.tool.as_ref() {
                    "Skill" => step.uses(UsedKind::Skill, &title),
                    "Agent" | "Task" => {
                        if let Some(raw) = block.input
                            && let Some(name) = json(raw.get())["subagent_type"].as_str()
                        {
                            step.uses(UsedKind::Subagent, name);
                        }
                    }
                    _ if kind == StepKind::Mcp => {
                        if let Some(name) = row
                            .attribution_mcp_server
                            .and_then(|s| serde_json::from_str::<String>(s.get()).ok())
                            .or_else(|| mcp(&step.tool).map(String::from))
                        {
                            step.uses(UsedKind::McpServer, &name);
                        }
                    }
                    _ => {}
                }
                step.call_id = block.id.unwrap_or_default().0.into();
                step.status = StepStatus::Unfinished;
                step.has_content = true;
                index.step(step);
            }
            // Results from tools that run on the server also appear in agent messages.
            kind if kind.ends_with("_tool_result") => {
                if let Some(number) = block
                    .tool_use_id
                    .as_ref()
                    .and_then(|id| index.finished(&id.0))
                {
                    let step = &mut index.steps[number];
                    step.status = if block.is_error || server_error(&block).is_some() {
                        StepStatus::Failed
                    } else {
                        StepStatus::Done
                    };
                    step.result = Some(at);
                    step.duration = elapsed(step.time, when);
                }
            }
            kind => index.unknown(kind),
        }
    }
}

/// The result of one call.
pub(super) fn result(row: &Row, block: &Block, when: Option<i64>, at: Span, index: &mut Index) {
    let id = block.tool_use_id.as_ref().map_or("", |id| &id.0);
    let Some(number) = index.finished(id) else {
        return;
    };
    let output = tools::Outcome::read(row.tool_use_result);
    // The reason for failure appears at the start, so we don't need the full output.
    let command = index.steps[number].kind == StepKind::Command;
    let has_exit = command
        && block.content.is_some_and(|v| {
            v.get().starts_with("\"Exit code ") || v.get().starts_with("\"Error: Exit code ")
        });
    let text = if has_exit || block.is_error || row.permission_decision.is_some() {
        block.content.map(plain).unwrap_or_default()
    } else {
        String::new()
    };
    let denied = denied(row, &text) || row.tool_denial_kind.is_some();
    let step = &mut index.steps[number];
    step.result = Some(at);
    if step.kind == StepKind::Read
        && let Some(file) = output.file
    {
        /// Extracts the path of the file actually opened, ignoring the file contents in the result.
        #[derive(serde::Deserialize)]
        struct Location {
            #[serde(rename = "filePath")]
            path: String,
        }
        if let Ok(file) = serde_json::from_str::<Location>(file.get()) {
            step.sensitive |= crate::sources::text::sensitive(std::path::Path::new(&file.path));
        }
    }
    step.duration = output
        .total_duration_ms
        .or(output.duration_ms)
        .or_else(|| {
            output
                .duration_seconds
                .filter(|v| *v >= 0.)
                .map(|s| (s * 1000.).round() as u64)
        })
        .or_else(|| elapsed(step.time, when));
    step.exit_code = output.exit_code.or_else(|| {
        if command {
            tools::exit_code(&text)
        } else {
            None
        }
    });
    if let Some(agent) = &output.agent_type {
        step.uses(UsedKind::Subagent, agent);
    }
    if let Some(skill) = &output.command_name {
        step.uses(UsedKind::Skill, skill);
    }
    if let Some(server) = row
        .attribution_mcp_server
        .and_then(|s| serde_json::from_str::<String>(s.get()).ok())
    {
        step.uses(UsedKind::McpServer, &server);
    }
    step.status = if denied {
        StepStatus::Denied
    } else if (output.timed_out_after_ms.is_some() && output.background_task_id.is_none())
        || output.success == Some(false)
    {
        StepStatus::Failed
    } else if output.interrupted {
        StepStatus::Interrupted
    } else if block.is_error {
        StepStatus::Failed
    } else {
        StepStatus::Done
    };
    step.child = output.agent_id.as_deref().map(Into::into);
    let question = &*step.tool == "AskUserQuestion";
    if step.status == StepStatus::Done
        && let Some((UsedKind::McpServer, name)) = step.used.first()
    {
        let name = name.clone();
        index.server(&name, None, "");
    }
    for file in output.changes() {
        index.change(number, file);
    }
    let answer = if denied {
        refusal(&text)
    } else if question {
        content::answers(row.tool_use_result)
    } else {
        None
    };
    if let Some(answer) = answer {
        index.turn(Speaker::Answer, &answer, when, at);
    }
}
