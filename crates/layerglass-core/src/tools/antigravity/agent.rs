//! Streaming input and output for Antigravity CLI. Sends a single user message, closes input, and
//! waits for the turn to finish.

use serde_json::{Value, json};
use std::borrow::Cow;
use std::path::{Path, PathBuf};

use super::sessions::tools::operation;
use crate::agents::{
    AgentCommand, Answer, Argument, Launch, LoginMethod, Outcome, OutputReader, Progress,
    RunFailure, Task, TaskKind,
};
use crate::fs::paths;

/// Runs agy independently without joining a shared session.
pub(super) struct Antigravity;

impl AgentCommand for Antigravity {
    /// See
    /// <https://github.com/google-antigravity/antigravity-cli/blob/d7c413c43d8e5c2f995c7e4181aa473fb46fc652/CHANGELOG.md#L482>
    /// for the terminal login command.
    fn login(&self) -> LoginMethod {
        LoginMethod::Terminal {
            command: "agy login".into(),
        }
    }

    /// The installation target is the command itself or the Homebrew version directory containing
    /// it.
    fn program(&self, client: &Path) -> Option<PathBuf> {
        paths::real_file(client).or_else(|| {
            ["bin/agy", "agy"]
                .into_iter()
                .find_map(|name| paths::real_file(&client.join(name)))
        })
    }

    /// The default automatic mode may approve workspace writes. Uses per-run settings to explicitly
    /// deny writes and allows only workspace edits when applying changes.
    fn launch(&self, task: &Task<'_>, _home: Option<&Path>, _servers: &[String]) -> Launch {
        let mut deny = vec!["command(*)", "mcp(*)", "read_url(*)", "execute_url(*)"];
        let mode = match task.kind {
            TaskKind::Review => {
                deny.push("write_file(*)");
                ""
            }
            TaskKind::Change => "accept-edits",
        };
        let settings = json!({
            "agentMode":mode,
            "toolPermission":"request-review",
            "allowNonWorkspaceAccess":false,
            "permissions":{"deny":deny}
        });
        let mut arguments = Vec::from(
            [
                "--no-server",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--settings",
            ]
            .map(Argument::from),
        );
        arguments.push(Argument::Text(settings.to_string().into()));
        if task.kind == TaskKind::Review {
            arguments.extend(["--json-schema".into(), Argument::SchemaFile]);
        }
        for dir in task.also {
            arguments.extend(["--add-dir".into(), Argument::Text(dir.into())]);
        }
        Launch {
            arguments,
            prompt_on_stdin: true,
            ..Launch::default()
        }
    }

    /// Streaming input uses one message per line. Newlines in the body must stay inside the JSON
    /// string.
    fn encode_prompt<'a>(&self, prompt: &'a str) -> Cow<'a, str> {
        let message = json!({"event":"user","message":{"content":prompt}});
        format!("{message}\n").into()
    }

    /// The final result and each step's progress update include an `event` field.
    fn reader(&self, _: TaskKind) -> Box<dyn OutputReader> {
        Box::<Stream>::default()
    }
}

/// Takes the answer only from `result` because streamed fragments may be incomplete.
#[derive(Default)]
struct Stream(Outcome);
impl OutputReader for Stream {
    /// Tool completion events provide call arguments. Failed tool calls don't count as edits.
    fn line(&mut self, line: &str) -> Option<Progress> {
        let row: Value = serde_json::from_str(line).ok()?;
        match row["event"].as_str()? {
            "step_update" => return progress(&row["step_update"]),
            "result" => {
                let result = &row["result"];
                if result["status"] == "SUCCESS"
                    && result["error"].as_str().is_none_or(str::is_empty)
                {
                    self.0.text = result
                        .get("structured_output")
                        .filter(|v| !v.is_null())
                        .map(Value::to_string)
                        .or_else(|| result["response"].as_str().map(str::to_owned));
                } else {
                    let reason = result["error"]
                        .as_str()
                        .or(result["error"]["message"].as_str())
                        .or(result["status"].as_str())
                        .unwrap_or("Antigravity error");
                    self.0.failure = Some(RunFailure::reported(reason));
                }
            }
            _ => (),
        }
        None
    }

    /// Preserves login, quota, or service errors when there's no successful result.
    fn finish(self: Box<Self>, exit: Option<i32>, errors: &str) -> Result<Answer, RunFailure> {
        self.0.finish(exit, errors)
    }
}

/// Reports only file paths explicitly present in the event. Never treats a tool name as a filename.
fn progress(step: &Value) -> Option<Progress> {
    let info = &step["tool_info"];
    if step["state"] != "DONE" || step["step_type"] != "tool" || !info["error"].is_null() {
        return None;
    }
    let name = step["tool_name"].as_str().or(info["name"].as_str())?;
    let args = &info["parameters"];
    let (kind, keys) = operation(name);
    if let Some(value) = keys.iter().find_map(|key| args[*key].as_str()) {
        return Some(Progress::operation(kind, value));
    }
    Some(Progress {
        kind,
        title: name.to_owned(),
        edited: vec![],
    })
}
