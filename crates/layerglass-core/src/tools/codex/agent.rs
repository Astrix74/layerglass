//! One-shot Codex tasks. For the event format, see
//! <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/exec/src/exec_events.rs>.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use crate::agents::{
    AgentCommand, Answer, Argument, Launch, LoginMethod, OutputReader, Progress, RunFailure, Task,
    TaskKind,
};
use crate::fs::paths;
use crate::model::{FailureReason, StepKind};

/// Inherits workspace restrictions and grants additional write access only to the two rules
/// directories. Keeps .git protected. See <https://learn.chatgpt.com/docs/permissions>.
const WRITE_PROFILE: &str = r#"permissions.layerglass={extends=":workspace",filesystem={":workspace_roots"={".codex"="write",".agents"="write"}}}"#;

/// Runs codex exec with the CLI from the selected installation.
pub(super) struct Codex;

impl AgentCommand for Codex {
    /// For the terminal login command, see <https://developers.openai.com/codex/cli/reference>.
    fn login(&self) -> LoginMethod {
        LoginMethod::Terminal {
            command: "codex login".into(),
        }
    }

    /// For a desktop installation, uses only the bundled CLI and never starts the graphical app.
    fn program(&self, client: &Path) -> Option<PathBuf> {
        if client.extension().is_some_and(|ext| ext == "app") {
            return paths::real_file(&client.join("Contents/Resources/codex-cli/bin/codex"));
        }
        paths::real_file(client).or_else(|| {
            [
                "bin/codex.js",
                "bin/codex",
                "codex",
                "codex-aarch64-apple-darwin",
                "codex-x86_64-apple-darwin",
            ]
            .into_iter()
            .find_map(|entry| paths::real_file(&client.join(entry)))
        })
    }

    /// Keeps the model, account, and provider. Disables hooks, notifications, plugins, and active
    /// MCP servers. The read-only sandbox allows reads across projects.
    fn launch(&self, task: &Task<'_>, home: Option<&Path>, servers: &[String]) -> Launch {
        let mut arguments = Vec::from(
            [
                "exec",
                "--json",
                "--skip-git-repo-check",
                "--ephemeral",
                "-c",
                "notify=[]",
                "-c",
                "features.hooks=false",
                "-c",
                "features.plugins=false",
                "-c",
                "features.apps=false",
                "-c",
                r#"approval_policy="never""#,
                "-c",
                r#"web_search="disabled""#,
                "-c",
                "features.multi_agent=false",
                "-c",
                "features.multi_agent_v2=false",
                "-c",
                "memories.use_memories=false",
            ]
            .map(Argument::from),
        );
        if !servers.is_empty() {
            arguments.extend(["-c".into(), Argument::Text(disable_servers(servers).into())]);
        }
        match task.kind {
            TaskKind::Review => arguments.extend([
                "--sandbox".into(),
                "read-only".into(),
                "--output-schema".into(),
                Argument::SchemaFile,
            ]),
            TaskKind::Change => {
                arguments.extend(
                    [
                        "-c",
                        r#"default_permissions="layerglass""#,
                        "-c",
                        WRITE_PROFILE,
                    ]
                    .map(Argument::from),
                );
                for folder in task.also {
                    arguments.extend(["--add-dir".into(), Argument::Text(folder.into())]);
                }
            }
        }
        arguments.push("-".into());
        Launch {
            arguments,
            remove_environment: vec![super::HOME_VARIABLE],
            environment: home
                .map(|p| (super::HOME_VARIABLE, p.into()))
                .into_iter()
                .collect(),
            prompt_on_stdin: true,
        }
    }

    /// Both task types use the same event stream format.
    fn reader(&self, _kind: TaskKind) -> Box<dyn OutputReader> {
        Box::<Stream>::default()
    }
}

/// Codex splits the left side of -c at dots. Using the full server name as a string key in the
/// inline table on the right preserves spaces and dots.
fn disable_servers(names: &[String]) -> String {
    let fields = names
        .iter()
        .map(|name| {
            let key = Value::String(name.clone())
                .to_string()
                .replace('\u{7f}', "\\u007f");
            format!("{key}={{enabled=false}}")
        })
        .collect::<Vec<_>>();
    format!("mcp_servers={{{}}}", fields.join(","))
}

/// The answer and termination status of one `exec` run. Some file changes appear only at
/// completion, while others are listed at the start.
#[derive(Default)]
struct Stream {
    edits: HashSet<(String, PathBuf)>,
    answer: Option<String>,
    error: Option<RunFailure>,
    retry: Option<RunFailure>,
    completed: bool,
}

impl OutputReader for Stream {
    /// Handles failure and completion events separately so intermediate explanations can't count as
    /// the final answer.
    fn line(&mut self, line: &str) -> Option<Progress> {
        let row: Value = serde_json::from_str(line).ok()?;
        match row["type"].as_str()? {
            "item.started" | "item.updated" | "item.completed" => {
                return self.item(&row["item"], row["type"] == "item.completed");
            }
            "turn.completed" => self.completed = true,
            "turn.failed" => {
                self.completed = false;
                self.error = Some(failure(
                    row["error"]["message"].as_str().unwrap_or("turn.failed"),
                ));
            }
            "error" => self.retry = Some(failure(row["message"].as_str()?)),
            _ => {}
        }
        None
    }

    /// An ordinary `error` may indicate only a reconnect. Only a complete answer and a normal exit
    /// can clear it. An explicit failure still takes precedence.
    fn finish(self: Box<Self>, exit: Option<i32>, errors: &str) -> Result<Answer, RunFailure> {
        if let Some(error) = self.error {
            return Err(error);
        }
        if exit == Some(0)
            && self.completed
            && let Some(text) = self.answer
        {
            return Ok(Answer { text });
        }
        Err(self
            .retry
            .unwrap_or_else(|| RunFailure::incomplete_with(exit, errors, failure)))
    }
}

impl Stream {
    /// Extracts command, search, and file edit progress by event type. Skips outer `tool_call`
    /// events that lack details of the actual call.
    fn item(&mut self, item: &Value, done: bool) -> Option<Progress> {
        let (kind, title) = match item["type"].as_str()? {
            "agent_message" if done && item["phase"] != "commentary" => {
                self.answer = item["text"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_owned);
                return None;
            }
            "error" if item["severity"] != "warning" => {
                self.error = Some(failure(item["message"].as_str()?));
                return None;
            }
            "file_change" => return self.edit(item),
            "command_execution" if !done => {
                return Some(Progress {
                    kind: StepKind::Command,
                    title: super::command::progress(item["command"].as_str()?),
                    edited: vec![],
                });
            }
            "web_search" if !done => (StepKind::Web, item["query"].as_str()?),
            "mcp_tool_call" if !done => (StepKind::Mcp, item["tool"].as_str()?),
            _ => return None,
        };
        Some(Progress {
            kind,
            title: title.to_owned(),
            edited: vec![],
        })
    }

    /// The start and completion events for a patch can list the same files. Reports only newly seen
    /// paths.
    fn edit(&mut self, item: &Value) -> Option<Progress> {
        if matches!(item["status"].as_str(), Some("failed" | "declined")) {
            return None;
        }
        let id = item["id"].as_str().unwrap_or_default();
        let edited: Vec<_> = item["changes"]
            .as_array()?
            .iter()
            .filter_map(|change| change["path"].as_str())
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
            .filter(|path| self.edits.insert((id.to_owned(), path.clone())))
            .collect();
        Some(Progress {
            kind: StepKind::Edit,
            title: edited.first()?.display().to_string(),
            edited,
        })
    }
}

/// Preserves the quota warning when the quota runs out, even if the message also suggests signing
/// in to a different account.
fn failure(message: &str) -> RunFailure {
    let mut failure = RunFailure::reported(message);
    if failure.reason == FailureReason::SignedOut
        && crate::agents::mentions_limit(&message.to_ascii_lowercase())
    {
        failure.reason = FailureReason::LimitReached;
    } else if failure.reason == FailureReason::Other && login_command(message) {
        failure.reason = FailureReason::SignedOut;
    }
    failure
}

/// Recognizes only commands that stand alone, appear in quotes, or follow an explicit request to
/// run them. Only whitespace may separate the two words of the command.
fn login_command(message: &str) -> bool {
    static LOGIN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r#"(?ix)
            ^\s*codex\s+login[.!?。！？]?\s*$
            | (?:^|\s)
              (?:
                  (?:run|re-run|use)\s+codex\s+login
                | ["'`‘“(\[]codex\s+login["'`’”)\]]
              )
              [.,;:!?，。；：！？]?(?:\s|$)
            "#,
        )
        .expect("the Codex login command regex should compile")
    });
    LOGIN.is_match(message)
}
