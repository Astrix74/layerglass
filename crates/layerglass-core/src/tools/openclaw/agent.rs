//! Runs `openclaw agent exec` locally without delivering messages to the Gateway. Passes the state
//! directory explicitly for nondefault setups.

use serde_json::{Value, json};
use std::path::{Path, PathBuf};

use crate::agents::{
    AgentCommand, Answer, Argument, Launch, LoginMethod, Outcome, OutputReader, Progress,
    RunFailure, Task, TaskKind,
};
use crate::fs::paths;
use crate::model::{FailureReason, StepKind};

const RUNTIME: &str = "Contents/Resources/runtime";
const SCRIPT: &str = "lib/node_modules/openclaw/openclaw.mjs";
const SQLITE: &str = "lib/libsqlite3.dylib";

/// Runs a temporary task with the selected installation.
pub(super) struct OpenClaw;

impl AgentCommand for OpenClaw {
    /// For the terminal sign-in command, see <https://docs.openclaw.ai/cli/models>.
    fn login(&self) -> LoginMethod {
        LoginMethod::Terminal {
            command: "openclaw models auth login".into(),
        }
    }

    /// The desktop app uses its bundled Bun runtime to run the script. If the script or SQLite
    /// library is missing, Layerglass keeps looking for another client.
    fn program(&self, client: &Path) -> Option<PathBuf> {
        if client.extension().is_some_and(|ext| ext == "app") {
            let runtime = client.join(RUNTIME);
            paths::real_file(&runtime.join(SCRIPT))?;
            paths::real_file(&runtime.join(SQLITE))?;
            let bun = runtime.join("bin/bun");
            return paths::real_file(&bun).filter(|real| *real == bun);
        }
        paths::real_file(client).or_else(|| {
            ["openclaw.mjs", "bin/openclaw", "openclaw"]
                .into_iter()
                .find_map(|name| paths::real_file(&client.join(name)))
        })
    }

    /// Passes the script and SQLite library as in the official desktop bundle verification command
    /// to avoid relying on a separate Node installation.
    fn configure_runtime(&self, program: &Path, launch: &mut Launch) {
        if let Some(runtime) = program.parent().and_then(Path::parent)
            && runtime.ends_with(RUNTIME)
            && program.ends_with("bin/bun")
        {
            launch
                .arguments
                .insert(0, Argument::Text(runtime.join(SCRIPT).into()));
            launch.environment.extend([
                ("OPENCLAW_SQLITE_LIBRARY", runtime.join(SQLITE).into()),
                ("OPENCLAW_NO_RESPAWN", "1".into()),
            ]);
        }
    }

    /// Reuses the model and credentials for this run and disables hooks, plugins, tool search and
    /// MCP services.
    fn launch(&self, task: &Task<'_>, home: Option<&Path>, _servers: &[String]) -> Launch {
        let mut tools = vec!["read"];
        if task.kind == TaskKind::Change {
            tools.extend(["write", "edit", "apply_patch"]);
        }
        // OpenClaw merges objects layer by layer and validates only at the end. Clear the original
        // map with null before passing an empty map so even services added after the scan can't
        // start.
        // https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/commands/agent-exec-input.ts#L132-L161
        let config = json!({
            "tools":{"allow":tools,"alsoAllow":[],"toolSearch":false,"fs":{"workspaceOnly":task.also.is_empty()}},
            "hooks":{"enabled":false,"internal":{"enabled":false}},
            "plugins":{"enabled":false},
            "mcp":{"servers":null}
        });
        Launch {
            arguments: vec![
                "agent".into(),
                "exec".into(),
                "--json".into(),
                "--message-file".into(),
                "-".into(),
                "--code-mode".into(),
                "direct".into(),
                "--config-override".into(),
                Argument::Text(config.to_string().into()),
                "--config-override".into(),
                r#"{"mcp":{"servers":{}}}"#.into(),
            ],
            environment: home
                .map(|dir| (super::places::STATE, dir.into()))
                .into_iter()
                .collect(),
            remove_environment: vec![
                super::places::STATE,
                super::places::CONFIG,
                "OPENCLAW_HOME",
                "OPENCLAW_WORKSPACE_DIR",
            ],
            prompt_on_stdin: true,
        }
    }

    /// The exec command emits only one summary. Tool names have no associated file paths.
    fn reader(&self, _: TaskKind) -> Box<dyn OutputReader> {
        Box::<Summary>::default()
    }
}

/// Stores the completion status and final answer from agent exec.
#[derive(Default)]
struct Summary {
    outcome: Outcome,
    json: String,
}

impl Summary {
    /// The agent exec command also reports refused connections as timeouts. Authentication failures
    /// and rate limits may yield only an exception and a description.
    fn failure(status: &str, error: &Value) -> RunFailure {
        let message = error["message"].as_str().unwrap_or(status);
        let mut failure = RunFailure::reported(message);
        failure.reason = match error["kind"].as_str() {
            Some("timeout") if message.starts_with("Couldn't connect to the AI service.") => {
                FailureReason::Offline
            }
            _ if status == "timeout" => FailureReason::TimedOut,
            Some("auth" | "auth_permanent") => FailureReason::SignedOut,
            Some("rate_limit" | "billing") => FailureReason::LimitReached,
            Some("exception")
                if message.starts_with(
                    "No route-compatible authentication source is configured for ",
                ) || message.starts_with("The model provider rejected your API key.") =>
            {
                FailureReason::SignedOut
            }
            Some("exception")
                if message.starts_with("Rate-limit recovery stopped")
                    || message.starts_with("Automatic rate-limit recovery is disabled") =>
            {
                FailureReason::LimitReached
            }
            _ => failure.reason,
        };
        failure
    }

    /// The CLI indents the entire object by default, so only the outermost closing brace starts a
    /// line. Decodes single-line objects directly.
    fn object(&mut self, line: &str) -> Option<Value> {
        if self.json.is_empty() && line.trim() != "{" {
            return serde_json::from_str(line).ok();
        }
        if self.json.len() + line.len() > 64 * 1024 * 1024 {
            self.json.clear();
            self.outcome.failure = Some(RunFailure {
                reason: FailureReason::Unreadable,
                detail: "output exceeds 64 MiB".into(),
            });
            return None;
        }
        self.json.push_str(line);
        if line.trim_end() == "}" {
            return serde_json::from_str(&std::mem::take(&mut self.json)).ok();
        }
        self.json.push('\n');
        None
    }
}

impl OutputReader for Summary {
    /// Treats a summary containing both text and an error as a failure. Neither the exit code nor
    /// `final` alone is enough.
    fn line(&mut self, line: &str) -> Option<Progress> {
        let row = self.object(line)?;
        let status = row["status"].as_str()?;
        if status == "ok" && row["ok"] == true && row["error"].is_null() {
            self.outcome.text = row["final"].as_str().map(str::to_owned);
        } else {
            self.outcome.failure = Some(Self::failure(status, &row["error"]));
        }
        let tools: Vec<_> = row["toolSummary"]["tools"]
            .as_array()?
            .iter()
            .filter_map(Value::as_str)
            .collect();
        let kind = if tools
            .iter()
            .any(|tool| matches!(*tool, "edit" | "write" | "apply_patch"))
        {
            StepKind::Edit
        } else {
            StepKind::Read
        };
        (!tools.is_empty()).then(|| Progress {
            kind,
            title: tools.join(", "),
            edited: vec![],
        })
    }

    /// Exit code 2 indicates a timeout. The process may time out before it can write a summary.
    fn finish(mut self: Box<Self>, exit: Option<i32>, errors: &str) -> Result<Answer, RunFailure> {
        if exit == Some(2) && self.outcome.failure.is_none() {
            self.outcome.failure = Some(RunFailure {
                reason: FailureReason::TimedOut,
                detail: errors.to_owned(),
            });
        }
        self.outcome.finish(exit, errors)
    }
}
