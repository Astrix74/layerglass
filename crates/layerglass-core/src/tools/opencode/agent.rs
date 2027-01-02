//! Runs one task in a standalone OpenCode service. Permissions apply only to this process.

use serde_json::{Value, json};
use std::path::{Path, PathBuf};

use crate::agents::{
    AgentCommand, Answer, Argument, Launch, LoginMethod, Outcome, OutputReader, Progress,
    RunFailure, Task, TaskKind,
};
use crate::fs::paths;
use crate::model::{FailureReason, StepKind};

/// Starts a standalone `opencode run` without connecting to the user's running background service.
pub(super) struct OpenCode;

impl AgentCommand for OpenCode {
    /// The terminal login command is documented at
    /// <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/cli/src/commands/handlers/auth/login.ts>.
    fn login(&self) -> LoginMethod {
        LoginMethod::Terminal {
            command: "opencode auth login".into(),
        }
    }

    /// Supports native installations and both npm packages. The desktop app can't run as a
    /// command-line client.
    fn program(&self, client: &Path) -> Option<PathBuf> {
        paths::real_file(client).or_else(|| {
            [
                "bin/opencode.cjs",
                "bin/opencode",
                "opencode",
                "Contents/Resources/opencode-cli",
            ]
            .into_iter()
            .find_map(|entry| paths::real_file(&client.join(entry)))
        })
    }

    /// Layers temporary agent and policy settings over model and provider settings. Denies every
    /// tool without explicit approval.
    fn launch(&self, task: &Task<'_>, home: Option<&Path>, _servers: &[String]) -> Launch {
        let mut permission = json!({"*":"deny","read":"allow","glob":"allow","grep":"allow"});
        if task.kind == TaskKind::Change {
            permission["edit"] = json!("allow");
            permission["write"] = json!("allow");
        }
        for folder in task.also {
            permission["external_directory"][format!("{}/*", folder.display())] = json!("allow");
        }
        let config = json!({
            "agent":{"layerglass":{"mode":"primary","description":"Layerglass","permission":permission}},
            "policies":[
                {"action":"mcp.use","resource":"*","effect":"deny"},
                {"action":"plugin.use","resource":"*","effect":"deny"}
            ]
        });
        let mut environment = vec![
            ("OPENCODE_CONFIG_CONTENT", config.to_string().into()),
            ("OPENCODE_DISABLE_AUTOUPDATE", "1".into()),
        ];
        if let Some(home) = home {
            environment.push(("OPENCODE_CONFIG_DIR", home.into()));
        }
        Launch {
            arguments: Vec::from(
                [
                    "--standalone",
                    "run",
                    "--format",
                    "json",
                    "--agent",
                    "layerglass",
                ]
                .map(Argument::from),
            ),
            remove_environment: vec![
                "OPENCODE_CONFIG_DIR",
                "XDG_CONFIG_HOME",
                "OPENCODE_CONFIG",
                "OPENCODE_CLI_CONFIG_CONTENT",
            ],
            environment,
            prompt_on_stdin: true,
        }
    }

    /// Each step has its own text and stop reason.
    fn reader(&self, _: TaskKind) -> Box<dyn OutputReader> {
        Box::<Stream>::default()
    }
}

/// Collects text fragments for one step and delivers them only when the step ends normally.
#[derive(Default)]
struct Stream {
    outcome: Outcome,
    text: String,
}

impl OutputReader for Stream {
    /// Reports only completed writes to the change log. Ignores failed tool attempts and
    /// intermediate reasoning.
    fn line(&mut self, line: &str) -> Option<Progress> {
        let row: Value = serde_json::from_str(line).ok()?;
        let part = &row["part"];
        match row["type"].as_str()? {
            "step_start" => {
                self.text.clear();
                self.outcome.text = None;
            }
            "text" => self.text.push_str(part["text"].as_str()?),
            "tool_use" if part["state"]["status"] == "completed" => {
                let args = &part["state"]["input"];
                let path = args["path"].as_str().or(args["filePath"].as_str());
                let (kind, title) = match part["tool"].as_str()? {
                    "read" => (StepKind::Read, path?),
                    "glob" | "grep" => (StepKind::Search, args["pattern"].as_str()?),
                    "edit" | "write" => (StepKind::Edit, path?),
                    "patch" => return patch(&part["state"]["metadata"]["metadata"]["files"]),
                    _ => return None,
                };
                return Some(Progress::operation(kind, title));
            }
            "step_finish" if part["reason"] == "stop" => {
                self.outcome.text = Some(std::mem::take(&mut self.text))
            }
            "error" => {
                let err = &row["error"];
                let mut failure = RunFailure::reported(
                    err["message"]
                        .as_str()
                        .or(err["data"]["message"].as_str())
                        .or(err["type"].as_str())
                        .unwrap_or("OpenCode error"),
                );
                if err["type"] == "provider.auth" || err["status"] == 401 {
                    failure.reason = FailureReason::SignedOut;
                } else if err["status"] == 429 {
                    failure.reason = FailureReason::LimitReached;
                }
                self.outcome.failure = Some(failure);
            }
            _ => (),
        }
        None
    }

    /// Requires a step that stopped normally even if the process exited successfully.
    fn finish(self: Box<Self>, exit: Option<i32>, errors: &str) -> Result<Answer, RunFailure> {
        self.outcome.finish(exit, errors)
    }
}

/// The patch completion event lists each changed file under two levels of `metadata`.
fn patch(files: &Value) -> Option<Progress> {
    let edited: Vec<_> = files
        .as_array()?
        .iter()
        .filter_map(|entry| entry["file"].as_str())
        .filter(|file| !file.is_empty())
        .map(PathBuf::from)
        .collect();
    Some(Progress {
        kind: StepKind::Edit,
        title: edited.first()?.display().to_string(),
        edited,
    })
}
