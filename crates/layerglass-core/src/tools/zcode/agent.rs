//! ZCode uses the Node CLI bundled with its desktop app. It loads runtime settings from a temporary
//! home folder and still resolves providers and credentials from its original data directory.

use serde_json::Value;
use std::path::{Path, PathBuf};

use crate::agents::{
    AgentCommand, Answer, Argument, Launch, Outcome, OutputReader, PrivateHome, Progress,
    RunFailure, Task, TaskKind,
};
use crate::fs::paths;
use crate::model::{FailureReason, StepKind};

/// Lists tools to remove in one comma-separated argument so ZCode doesn't interpret the next
/// argument as a tool name.
const DISALLOWED: &str = "AskUserQuestion,Bash,Agent,Browser,EnterPlanMode,ExitPlanMode,Skill,SendMessage,WebFetch,CreateSession,ForkSession,SendToSession,InterruptSession,RenameSession,ReadSession,ListSessions,WaitSessions,ListModels,TaskStop,TodoRead,TodoWrite";

/// Runs ZCode's noninteractive command. Login uses the desktop app, which shares the same
/// credentials.
pub(super) struct ZCode;

impl AgentCommand for ZCode {
    /// The desktop app's main executable doesn't accept these arguments. Only the script in its
    /// resources directory works.
    fn program(&self, client: &Path) -> Option<PathBuf> {
        if client.extension().is_some_and(|ext| ext == "app") {
            return paths::real_file(&client.join("Contents/Resources/glm/zcode.cjs"));
        }
        paths::real_file(client).or_else(|| {
            ["bin/zcode", "zcode", "zcode.cjs"]
                .into_iter()
                .find_map(|name| paths::real_file(&client.join(name)))
        })
    }

    /// The desktop script is outside the standalone CLI's default directory, so the provider file
    /// in the same app must be specified explicitly.
    fn private_home(&self, program: &Path, home: &Path) -> Option<PrivateHome> {
        let mut environment = vec![
            ("ZCODE_DATA_BASE_DIR", home.parent().unwrap_or(home).into()),
            (
                "ZCODE_PERSONAL_PROVIDER_CONFIG_FILE",
                home.join("v2/provider_config.json").into(),
            ),
        ];
        if program.ends_with("Contents/Resources/glm/zcode.cjs")
            && let Some(resources) = program.parent().and_then(Path::parent)
        {
            environment.push((
                "ZCODE_BUILTIN_PROVIDER_CONFIG_FILE",
                resources.join("config/provider/zcode-builtin.json").into(),
            ));
        }
        Some(PrivateHome {
            settings: ".zcode/cli/config.json",
            text: r#"{"features":{"mcp":false,"subagent":false,"memory":false,"skill":false},"plugins":{"enabled":false},"hooks":{"enabled":false}}"#,
            environment,
        })
    }

    /// The CLI accepts the prompt only as an argument. Reviews use both plan mode and a tool deny
    /// list.
    fn launch(&self, task: &Task<'_>, _home: Option<&Path>, _servers: &[String]) -> Launch {
        let (mode, tools) = match task.kind {
            TaskKind::Review => ("plan", format!("{DISALLOWED},Edit,Write")),
            TaskKind::Change => ("edit", DISALLOWED.to_owned()),
        };
        Launch {
            arguments: vec![
                "--prompt".into(),
                Argument::Prompt,
                "--mode".into(),
                mode.into(),
                "--disallowed-tools".into(),
                tools.as_str().into(),
                "--output-format".into(),
                "stream-json".into(),
                "--no-color".into(),
            ],
            remove_environment: vec![
                "ZCODE_HOME",
                "ZCODE_STORAGE_DIR",
                "ZCODE_BUILTIN_PROVIDER_CONFIG_FILE",
                "ZCODE_BUILTIN_PROVIDER_BUNDLED_CONFIG_FILE",
                "ZCODE_LOG_DIR",
                "ZCODE_SESSION_DB_PATH",
            ],
            ..Launch::default()
        }
    }

    /// Both modes emit the same events.
    fn reader(&self, _: TaskKind) -> Box<dyn OutputReader> {
        Box::<Stream>::default()
    }
}

/// Uses only dispatch events and the final result. Skips requests and error stack traces that might
/// contain sensitive data.
#[derive(Default)]
struct Stream(Outcome);

impl OutputReader for Stream {
    /// Reports the edit target at dispatch so it stays in the change log even if the edit is later
    /// canceled.
    fn line(&mut self, line: &str) -> Option<Progress> {
        let row: Value = serde_json::from_str(line).ok()?;
        let data = &row["payload"];
        match row["type"].as_str()? {
            "tool.updated" if data["kind"] == "scheduled" => {
                let (kind, key) = match data["toolName"].as_str()? {
                    "Read" => (StepKind::Read, "file_path"),
                    "Grep" | "Glob" => (StepKind::Search, "pattern"),
                    "Edit" | "Write" => (StepKind::Edit, "file_path"),
                    _ => return None,
                };
                return Some(Progress::operation(kind, data["input"][key].as_str()?));
            }
            "turn.failed" => {
                let error = &data["error"];
                let mut failure = RunFailure::reported(
                    error["message"]
                        .as_str()
                        .or(error["code"].as_str())
                        .unwrap_or("ZCode turn failed"),
                );
                match error["attribution"]["reason"].as_str() {
                    Some("auth_failed") => failure.reason = FailureReason::SignedOut,
                    Some("rate_limit" | "quota_exceeded") => {
                        failure.reason = FailureReason::LimitReached
                    }
                    _ => (),
                }
                self.0.failure = Some(failure);
            }
            "result" => self.0.text = row["response"].as_str().map(str::to_owned),
            _ => (),
        }
        None
    }

    /// Background tasks can outlast a turn. Only the final `result` ends the task.
    fn finish(self: Box<Self>, exit: Option<i32>, errors: &str) -> Result<Answer, RunFailure> {
        self.0.finish(exit, errors)
    }
}
