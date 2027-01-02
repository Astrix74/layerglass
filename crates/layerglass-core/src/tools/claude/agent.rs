//! One-shot tasks in Claude Code. For the arguments, see
//! <https://code.claude.com/docs/en/cli-reference>.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::agents::{
    AgentCommand, Answer, Argument, Launch, LoginMethod, OutputReader, Progress, RunFailure, Task,
    TaskKind,
};
use crate::fs::paths;
use crate::model::{FailureReason, StepKind};

/// Runs claude -p in the selected client.
pub(super) struct Claude;

impl AgentCommand for Claude {
    /// For the terminal login command, see <https://code.claude.com/docs/en/cli-reference>.
    fn login(&self) -> LoginMethod {
        LoginMethod::Terminal {
            command: "claude auth login".into(),
        }
    }

    /// The native executable may link into the app bundle. Newer npm packages use bin/claude.exe as
    /// the entry point and older ones use cli.js.
    fn program(&self, client: &Path) -> Option<PathBuf> {
        paths::real_file(client).or_else(|| {
            ["bin/claude.exe", "cli.js", "bin/claude", "claude"]
                .into_iter()
                .find_map(|entry| paths::real_file(&client.join(entry)))
        })
    }

    /// Reviews allow only reading and searching. Editing protected directories requires
    /// bypassPermissions. Bash stays unavailable.
    fn launch(&self, task: &Task<'_>, home: Option<&Path>, _servers: &[String]) -> Launch {
        let mut arguments=Vec::from([
            "-p","--output-format","stream-json","--verbose","--no-session-persistence",
            "--strict-mcp-config","--settings",
            r#"{"disableAllHooks":true,"permissions":{"blockReadsOutsideWorkingDirectories":true}}"#,
            "--disallowedTools","mcp__*",
        ].map(Argument::from));
        for folder in task.also {
            arguments.extend(["--add-dir".into(), Argument::Text(folder.into())]);
        }
        match task.kind {
            TaskKind::Review => arguments.extend([
                "--tools".into(),
                "Read,Glob,Grep".into(),
                "--permission-mode".into(),
                "dontAsk".into(),
                "--json-schema".into(),
                Argument::Schema,
            ]),
            TaskKind::Change => arguments.extend(
                [
                    "--tools",
                    "Read,Glob,Grep,Edit,Write",
                    "--permission-mode",
                    "bypassPermissions",
                ]
                .map(Argument::from),
            ),
        }
        Launch {
            arguments,
            remove_environment: vec![super::CONFIG_DIR_VARIABLE],
            environment: home
                .map(|p| (super::CONFIG_DIR_VARIABLE, p.into()))
                .into_iter()
                .collect(),
            prompt_on_stdin: true,
        }
    }

    /// Keeps only the final result and failure reason for the current run.
    fn reader(&self, kind: TaskKind) -> Box<dyn OutputReader> {
        Box::new(Stream {
            kind,
            answer: None,
            error: None,
        })
    }
}

/// In stream-json, the result event supplies the final answer. Intermediate explanations don't
/// count.
struct Stream {
    kind: TaskKind,
    answer: Option<Answer>,
    error: Option<RunFailure>,
}

impl OutputReader for Stream {
    /// A single assistant message can initiate several edits. Progress includes every changed path
    /// on this line.
    fn line(&mut self, line: &str) -> Option<Progress> {
        let row: Value = serde_json::from_str(line).ok()?;
        match row["type"].as_str()? {
            "assistant" => {
                let blocks = row["message"]["content"].as_array()?;
                if let Some(code) = row["error"].as_str() {
                    let text = blocks
                        .iter()
                        .find_map(|block| block["text"].as_str())
                        .unwrap_or(code);
                    self.record(api_failure(&row, code, text));
                }
                return tools(blocks);
            }
            "system" if row["subtype"] == "api_error" => {
                self.record(RunFailure::reported(row["error"]["message"].as_str()?));
            }
            "rate_limit_event" if row["rate_limit_info"]["status"] == "rejected" => {
                self.error = Some(RunFailure {
                    reason: FailureReason::LimitReached,
                    detail: String::new(),
                });
            }
            "result" => self.result(&row),
            _ => {}
        }
        None
    }

    /// The `subtype` field can be `success` even when the quota runs out. Neither this field nor
    /// the exit code alone is conclusive.
    fn finish(self: Box<Self>, exit: Option<i32>, errors: &str) -> Result<Answer, RunFailure> {
        if let Some(error) = self.error {
            return Err(error);
        }
        if exit == Some(0)
            && let Some(answer) = self.answer
        {
            return Ok(answer);
        }
        Err(RunFailure::incomplete(exit, errors))
    }
}

impl Stream {
    /// Prevents a generic failure summary from overriding a known login or quota issue.
    fn record(&mut self, failure: RunFailure) {
        if let Some(cause) = &mut self.error
            && matches!(
                cause.reason,
                FailureReason::SignedOut | FailureReason::LimitReached
            )
            && !matches!(
                failure.reason,
                FailureReason::SignedOut | FailureReason::LimitReached
            )
        {
            if cause.detail.is_empty() {
                cause.detail = failure.detail;
            }
        } else {
            self.error = Some(failure);
        }
    }

    /// Prefers a schema-validated object for reviews. Passes plain text to the caller for JSON
    /// extraction.
    fn result(&mut self, row: &Value) {
        let result = row["result"].as_str().filter(|s| !s.trim().is_empty());
        let subtype = row["subtype"].as_str().unwrap_or_default();
        if row["is_error"] == true || subtype != "success" {
            let detail = result
                .or_else(|| {
                    row["errors"]
                        .as_array()?
                        .iter()
                        .rev()
                        .find_map(Value::as_str)
                })
                .or_else(|| row["api_error"]["message"].as_str())
                .unwrap_or(subtype);
            self.record(api_failure(
                row,
                row["api_error_type"].as_str().unwrap_or_default(),
                detail,
            ));
            return;
        }
        self.error = None;
        let value = &row["structured_output"];
        let text = if self.kind == TaskKind::Review && value.is_object() {
            Some(value.to_string())
        } else {
            result.map(str::to_owned)
        };
        self.answer = text.map(|text| Answer { text });
    }
}

/// Prefers the status and error category returned by the service. Preserves details for the user,
/// such as when service resumes.
fn api_failure(row: &Value, code: &str, detail: &str) -> RunFailure {
    let mut error = RunFailure::reported(detail);
    match (row["api_error_status"].as_u64(), code) {
        (Some(401), _) | (_, "authentication_error" | "authentication_failed") => {
            error.reason = FailureReason::SignedOut
        }
        (Some(429), _) | (_, "rate_limit_error" | "rate_limit" | "billing_error") => {
            error.reason = FailureReason::LimitReached
        }
        _ if row["subtype"] == "error_max_structured_output_retries" => {
            error.reason = FailureReason::Unreadable
        }
        _ => {}
    }
    error
}

/// Reports paths as soon as tool calls start, even if cancellation prevents the corresponding
/// results from arriving.
fn tools(blocks: &[Value]) -> Option<Progress> {
    let mut step = None;
    for block in blocks.iter().filter(|block| block["type"] == "tool_use") {
        let input = &block["input"];
        let (kind, title) = match block["name"].as_str() {
            Some("Read") => (StepKind::Read, input["file_path"].as_str()),
            Some("Glob" | "Grep") => (StepKind::Search, input["pattern"].as_str()),
            Some("Edit" | "Write" | "MultiEdit") => (StepKind::Edit, input["file_path"].as_str()),
            _ => continue,
        };
        let Some(title) = title.filter(|s| !s.is_empty()) else {
            continue;
        };
        let progress = step.get_or_insert_with(|| Progress {
            kind,
            title: title.to_owned(),
            edited: Vec::new(),
        });
        if kind == StepKind::Edit {
            if progress.edited.is_empty() {
                progress.kind = kind;
                progress.title = title.to_owned();
            }
            progress.edited.push(PathBuf::from(title));
        }
    }
    step
}
