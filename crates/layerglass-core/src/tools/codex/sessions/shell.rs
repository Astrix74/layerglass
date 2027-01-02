//! Legacy mode may omit `exec_command_end`. In that case, pairs raw commands with output by call
//! ID.
//! <https://github.com/openai/codex/blob/cc8ab2ea5654c15673ca3095fee461c88429a0c3/codex-rs/rollout/src/policy.rs#L187-L194>

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::Value;
use serde_json::value::RawValue;

use super::super::command;
use super::records::Row;
use crate::model::{PartKind, StepKind, StepStatus};
use crate::sessions::{Index, Part, Span, Step, command::outline};

/// Maps command IDs to step positions until the next turn starts so a completion event can replace
/// the raw call.
#[derive(Default)]
pub(super) struct Commands(HashMap<String, usize>);

impl Commands {
    /// Handles only command tools. Skips duplicate conversation, patches and other actions in the
    /// raw stream.
    pub(super) fn read(&mut self, payload: &str, when: Option<i64>, at: Span, index: &mut Index) {
        let Ok(raw) = serde_json::from_str::<Call>(payload) else {
            return;
        };
        let Some(id) = raw.call_id.as_deref().or(raw.id.as_deref()) else {
            return;
        };
        match raw.kind.as_str() {
            "function_call" | "local_shell_call" => {
                if self.0.contains_key(id) {
                    return;
                }
                let Some(text) = raw.command() else { return };
                let mut step = Step::new(
                    StepKind::Command,
                    &title(&text, StepKind::Command),
                    when,
                    at,
                );
                step.call_id = id.into();
                step.has_content = true;
                step.status = StepStatus::Unfinished;
                self.0.insert(id.to_owned(), index.step(step));
            }
            "function_call_output" if self.0.contains_key(id) => {
                let Some(number) = index.finished(id) else {
                    return;
                };
                let step = &mut index.steps[number];
                let Some((_, code)) = raw.output() else {
                    index.damaged += 1;
                    return;
                };
                step.result = Some(at);
                step.duration = step
                    .time
                    .zip(when)
                    .and_then(|(a, b)| u64::try_from(b.checked_sub(a)?).ok());
                step.exit_code = code;
                step.status = if step.exit_code.is_some_and(|v| v != 0) {
                    StepStatus::Failed
                } else {
                    StepStatus::Done
                };
            }
            _ => {}
        }
    }

    /// When both the raw call and the completion event are present, uses the completion event
    /// because it includes the parsed result.
    pub(super) fn complete(&mut self, id: &str, step: Step, index: &mut Index) {
        if let Some(&number) = self.0.get(id) {
            index.finished(id);
            index.steps[number] = step;
        } else {
            self.0.insert(id.to_owned(), index.step(step));
        }
    }
}

/// Uses only the first line for the title. A later line may mention a credentials file. In that
/// case, passes the full command to the step builder to decide how to display it. Handles read and
/// search commands here because they bypass that code.
pub(super) fn title(command: &str, kind: StepKind) -> String {
    match outline(command) {
        Some(_) if kind == StepKind::Command => command.to_owned(),
        Some(outline) => outline,
        None => command.lines().next().unwrap_or_default().to_owned(),
    }
}

/// A raw command call or result. Leaves other model content unexpanded.
#[derive(Deserialize)]
struct Call<'a> {
    #[serde(rename = "type")]
    kind: String,
    id: Option<String>,
    call_id: Option<String>,
    name: Option<String>,
    #[serde(borrow)]
    arguments: Option<&'a RawValue>,
    #[serde(borrow)]
    action: Option<&'a RawValue>,
    #[serde(borrow)]
    output: Option<&'a RawValue>,
}

impl Call<'_> {
    /// `exec_command` stores a script string. The legacy shell stores an argument array.
    fn command(&self) -> Option<String> {
        /// Extracts the `command` or `cmd` field from either command record format.
        #[derive(Deserialize)]
        struct Input {
            #[serde(alias = "cmd")]
            command: Value,
        }
        let input: Input = if self.kind == "local_shell_call" {
            serde_json::from_str(self.action?.get()).ok()?
        } else {
            if !matches!(
                self.name.as_deref()?,
                "exec_command" | "shell" | "shell_command"
            ) {
                return None;
            }
            let args: String = serde_json::from_str(self.arguments?.get()).ok()?;
            serde_json::from_str(&args).ok()?
        };
        match input.command {
            Value::String(text) => Some(text),
            args => Some(command::full(
                &serde_json::from_value::<Vec<String>>(args).ok()?,
            )),
        }
    }

    /// The legacy shell stores the exit code in JSON. `exec_command` writes it in a line of output
    /// metadata.
    fn output(&self) -> Option<(String, Option<i32>)> {
        let raw = self.output?.get();
        let text: String = serde_json::from_str(raw).unwrap_or_else(|_| raw.to_owned());
        if let Ok(value) = serde_json::from_str::<Value>(&text)
            && let Some(code) = value.pointer("/metadata/exit_code").and_then(Value::as_i64)
            && let Some(body) = value.get("output").and_then(Value::as_str)
        {
            return Some((body.to_owned(), i32::try_from(code).ok()));
        }
        let code = text
            .lines()
            .take_while(|line| *line != "Output:")
            .find_map(|line| line.strip_prefix("Process exited with code ")?.parse().ok());
        Some((text, code))
    }
}

/// Uses the positions of the call and result lines to retrieve the full command and output when the
/// step expands.
pub(super) fn parts(call: &str, result: Option<&str>) -> Vec<Part> {
    let read = |line| {
        let row: Row = serde_json::from_str(line).ok()?;
        serde_json::from_str::<Call>(row.payload?.get()).ok()
    };
    let command = read(call)
        .and_then(|raw| raw.command())
        .and_then(|text| Part::text(PartKind::Command, text));
    let output = result
        .and_then(read)
        .and_then(|raw| raw.output())
        .and_then(|(text, _)| Part::text(PartKind::Output, text));
    command.into_iter().chain(output).collect()
}
