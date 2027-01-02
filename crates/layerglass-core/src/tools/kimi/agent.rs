//! A single Kimi Code task. An explicitly supplied agent restricts the tools available for this
//! run.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::agents::{
    AgentCommand, Answer, Argument, Launch, LoginMethod, Outcome, OutputReader, Progress,
    RunFailure, Task, TaskKind,
};
use crate::fs::paths;
use crate::model::StepKind;

/// Runs a noninteractive Kimi Code command.
pub(super) struct Kimi;

impl AgentCommand for Kimi {
    /// For the terminal sign-in command, see
    /// <https://www.kimi.com/code/docs/en/kimi-code-cli/reference/kimi-command>.
    fn login(&self) -> LoginMethod {
        LoginMethod::Terminal {
            command: "kimi login".into(),
        }
    }

    /// The npm package uses dist/main.mjs. A native installation can also point directly to the
    /// executable.
    fn program(&self, client: &Path) -> Option<PathBuf> {
        paths::real_file(client).or_else(|| {
            ["dist/main.mjs", "bin/kimi", "kimi"]
                .into_iter()
                .find_map(|entry| paths::real_file(&client.join(entry)))
        })
    }

    /// Print mode automatically approves tool calls, so the agent gets only read and search tools
    /// and the editing tools the task requires.
    fn launch(&self, task: &Task<'_>, home: Option<&Path>, _servers: &[String]) -> Launch {
        let tools = match task.kind {
            TaskKind::Review => "Read, Grep, Glob",
            TaskKind::Change => "Read, Grep, Glob, Edit, Write",
        };
        let mut arguments = Vec::from(
            [
                "-p",
                "--stdin",
                "--output-format",
                "stream-json",
                "--agent-file",
            ]
            .map(Argument::from),
        );
        arguments.push(Argument::File {
            name: "layerglass.md",
            text: format!("---\nname: layerglass\ndescription: Layerglass task\ntools: {tools}\n---\nFollow user instructions.\n"),
        });
        for path in task.also {
            arguments.extend(["--add-dir".into(), Argument::Text(path.into())]);
        }
        Launch {
            arguments,
            remove_environment: vec!["KIMI_CODE_HOME"],
            environment: home
                .map(|dir| ("KIMI_CODE_HOME", dir.into()))
                .into_iter()
                .collect(),
            prompt_on_stdin: true,
        }
    }

    /// Both regular replies and tool calls use line-delimited JSON.
    fn reader(&self, _: TaskKind) -> Box<dyn OutputReader> {
        Box::<Stream>::default()
    }
}

/// Only the last standalone reply counts as the conclusion. Excludes tool results and session
/// resume prompts.
#[derive(Default)]
struct Stream(Outcome);

impl OutputReader for Stream {
    /// A message can contain several operations. Retains every edit target.
    fn line(&mut self, line: &str) -> Option<Progress> {
        let row: Value = serde_json::from_str(line).ok()?;
        if row["type"] == "error" {
            self.0.failure = Some(RunFailure::reported(
                row["message"]
                    .as_str()
                    .or(row["code"].as_str())
                    .unwrap_or(line),
            ));
        }
        if row["role"] != "assistant" {
            return None;
        }
        let mut calls = row["tool_calls"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(operation);
        let Some(mut step) = calls.next() else {
            let text = row["content"].as_str()?;
            if !hook_notice(text) {
                self.0.text = Some(text.to_owned());
            }
            return None;
        };
        self.0.text = None;
        for call in calls {
            if call.kind == StepKind::Edit && step.kind != StepKind::Edit {
                step = call;
            } else {
                step.edited.extend(call.edited);
            }
        }
        Some(step)
    }

    /// A sign-in error may be followed by a hint about the log location.
    fn finish(self: Box<Self>, exit: Option<i32>, errors: &str) -> Result<Answer, RunFailure> {
        self.0.finish(exit, errors)
    }
}

/// The arguments in a tool call are themselves a JSON string.
fn operation(call: &Value) -> Option<Progress> {
    let f = &call["function"];
    let args: Value = serde_json::from_str(f["arguments"].as_str()?).ok()?;
    let name = f["name"].as_str()?;
    let (kind, key) = match name {
        "Read" => (StepKind::Read, "path"),
        "Grep" | "Glob" => (StepKind::Search, "pattern"),
        "Edit" | "Write" => (StepKind::Edit, "path"),
        _ => return None,
    };
    Some(Progress::operation(kind, args[key].as_str()?))
}

/// The printer also labels hook notices as assistant messages, so the title must consist of a known
/// event name followed by a fixed suffix.
fn hook_notice(text: &str) -> bool {
    let Some((title, body)) = text.split_once("\n\n") else {
        return false;
    };
    !body.is_empty()
        && title
            .strip_suffix(" hook")
            .or_else(|| title.strip_suffix(" hook blocked"))
            .is_some_and(|event| super::schema::EVENTS.contains(&event))
}
