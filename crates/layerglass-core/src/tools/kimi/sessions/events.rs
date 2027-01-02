//! Kimi display events and persisted messages can refer to the same call. Merges them by ID and
//! rereads the content by position.
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/task/agent/types.ts>

use super::reader::{Reader, message, words};
use crate::model::{HookRun, StepDetails, StepFact::*, StepKind, StepStatus, TokenUse, UsedKind};
use crate::sessions::{
    Index, Span, Step,
    facts::{mcp, number},
    message::{elapsed, string, tokens},
};
use serde_json::{Value, json};

/// Display events sometimes have an extra envelope that may hold the timestamp and type.
pub(super) fn decode(line: &str) -> serde_json::Result<Value> {
    let mut row: Value = serde_json::from_str(line)?;
    if let Some(envelope) = row.get("envelope").or_else(|| {
        (matches!(
            string(&row["type"]),
            "envelope"
                | "tool.call.started"
                | "tool.result"
                | "turn.step.completed"
                | "turn.step.retrying"
                | "turn.ended"
                | "task.started"
                | "task.terminated"
                | "subagent.spawned"
                | "subagent.completed"
                | "mcp.server_failed"
        ) || row["payload"]["type"].is_string())
        .then_some(&row)
    }) && envelope["payload"].is_object()
    {
        let mut inner = envelope["payload"].clone();
        for key in ["time", "type", "toolCallId", "turnId"] {
            if inner[key].is_null() {
                inner[key] = envelope.get(key).unwrap_or(&row[key]).clone();
            }
        }
        row = inner;
    }
    let id = row
        .get("toolCallId")
        .or(row.get("callId"))
        .unwrap_or(&row["id"]);
    match string(&row["type"]) {
        "tool.call.started" => {
            let mut args = row["args"].clone();
            if let Some(s) = args.as_str() {
                args = crate::sessions::facts::json(s);
            }
            if !args.is_object() {
                args = json!({});
            }
            for key in ["command", "cwd", "path", "url"] {
                if args[key].is_null() && row["display"][key].is_string() {
                    args[key] = row["display"][key].clone();
                }
            }
            row["message"] = json!({"role":"assistant","toolCalls":[{"id":id,"arguments":args,"name":row["name"]}]});
        }
        "tool.result" => {
            row["message"] = json!({"role":"tool","toolCallId":id,"content":row["output"].get("content").unwrap_or(&row["output"]),"note":row["note"],"isError":row["isError"],"durationMs":row["durationMs"]})
        }
        _ => {}
    }
    Ok(row)
}

/// When two sources report usage for the same turn, pairs matching entries in order and counts each
/// pair once.
pub(super) fn usage(reader: &mut Reader, index: &mut Index, value: &Value, report: bool) {
    let n = |k: &str| value[k].as_u64().unwrap_or_default();
    let current = TokenUse {
        input: n("inputOther").saturating_add(n("inputCacheCreation")),
        cached: n("inputCacheRead"),
        output: n("output"),
        thinking: value["reasoning"].as_u64(),
    };
    if let Some(n) = reader.steps.iter().position(|v| *v == (!report, current)) {
        reader.steps.remove(n);
        return;
    }
    reader.steps.push((report, current));
    tokens(
        index,
        current.input,
        current.cached,
        current.output,
        current.thinking,
    );
}

/// Completes the original step when a background command ends. Matches tasks without a parent call
/// ID by their own IDs.
pub(super) fn task(
    reader: &mut Reader,
    row: &Value,
    time: Option<i64>,
    at: Span,
    index: &mut Index,
) {
    let info = &row["info"];
    let id = string(&info["taskId"]);
    let target = info["parentToolCallId"]
        .as_str()
        .or(row["toolCallId"].as_str())
        .and_then(|id| reader.calls.get(id))
        .or(reader.tasks.get(id));
    let n = if let Some(n) = target {
        *n
    } else if let Some(command) = info["command"].as_str() {
        let mut step = Step::new(
            StepKind::Command,
            command,
            info["startedAt"].as_i64().or(time),
            at,
        );
        step.has_content = true;
        step.display_only = true;
        index.step(step)
    } else {
        return;
    };
    if !id.is_empty() {
        reader.tasks.insert(id.into(), n);
    }
    let step = &mut index.steps[n];
    if at != step.call {
        step.related.push(at);
    }
    step.exit_code = info["exitCode"]
        .as_i64()
        .and_then(|v| v.try_into().ok())
        .or(step.exit_code);
    step.status = match string(&info["status"]) {
        "timed_out" | "failed" | "lost" => StepStatus::Failed,
        "killed" => StepStatus::Interrupted,
        "completed" => StepStatus::Done,
        _ => StepStatus::Unfinished,
    };
    step.duration = elapsed(
        info["startedAt"].as_i64().or(step.time),
        info["endedAt"].as_i64(),
    )
    .or(step.duration);
}

/// Subagent usage belongs to this operation and doesn't count toward the main session.
pub(super) fn child(row: &Value, time: Option<i64>, at: Span, index: &mut Index) {
    if let Some(id) = row["subagentId"].as_str()
        && let Some(step) = index
            .steps
            .iter_mut()
            .rev()
            .find(|s| s.child.as_deref() == Some(id))
    {
        step.related.push(at);
        step.duration = elapsed(step.time, time);
        step.status = match string(&row["type"]) {
            "subagent.failed" => StepStatus::Failed,
            "subagent.cancelled" => StepStatus::Interrupted,
            _ => StepStatus::Done,
        };
    }
}

/// A hook gets its own step when the source explicitly records the triggering event.
pub(super) fn origin(row: &Value, index: &mut Index, time: Option<i64>, at: Span) -> bool {
    if let Some(hook) = hook(row) {
        index.hook(&hook.event, "", hook.status);
        if let Some(step) = index
            .steps
            .last_mut()
            .filter(|s| s.kind == StepKind::Hook && *s.title == hook.event)
        {
            step.related.push(at);
            if hook.status == StepStatus::Denied {
                step.status = hook.status;
            }
        } else {
            let mut step = Step::new(StepKind::Hook, &hook.event, time, at);
            step.has_content = true;
            step.status = hook.status;
            index.step(step);
        }
        return true;
    }
    let source = &row["message"]["origin"];
    if source["kind"] == "skill_activation" && source["trigger"] == "user-slash" {
        index.used(UsedKind::Skill, string(&source["skillName"]), false);
    }
    false
}

/// The source indicates only whether the hook blocked the action. It can't establish a command or
/// exit code.
pub(super) fn hook(row: &Value) -> Option<HookRun> {
    let origin = [
        &row["origin"],
        &row["message"]["origin"],
        &row["entry"]["origin"],
    ]
    .into_iter()
    .find(|v| v["kind"] == "hook_result")?;
    Some(HookRun {
        event: origin["event"].as_str()?.into(),
        command: String::new(),
        status: if origin["blocked"] == true {
            StepStatus::Denied
        } else {
            StepStatus::Done
        },
        duration: None,
        exit_code: None,
        output: words(row),
    })
}

/// Combines command arguments, background tasks, retries and subagent usage when the step expands.
pub(super) fn details(step: &Step, call: &str, _: Option<&str>, related: &[String]) -> StepDetails {
    let mut d = StepDetails::default();
    let mut limit = None;
    for row in std::iter::once(call)
        .chain(related.iter().map(String::as_str))
        .filter_map(|s| decode(s).ok())
    {
        if let Some(run) = hook(&row) {
            d.hooks.push(run);
            continue;
        }
        let args = super::tools::arguments(&message(&row)["toolCalls"][step.block]);
        let info = &row["info"];
        if step.kind == StepKind::Command {
            let purpose = row
                .get("description")
                .or(args.get("description"))
                .unwrap_or(&info["description"]);
            let folder = row["display"].get("cwd").unwrap_or(&args["cwd"]);
            limit = info["timeoutMs"]
                .as_u64()
                .or(limit)
                .or_else(|| args["timeout"].as_u64()?.checked_mul(1000));
            d.command(
                purpose,
                folder,
                None,
                args["run_in_background"] == true || info["detached"] == true,
            );
            if info["status"] == "timed_out" {
                d.add(TimedOut);
            }
        }
        if step.kind == StepKind::Subagent {
            d.field(row["subagentName"].as_str(), |name| Agent { name });
            d.field(row["model"].as_str(), |name| Model { name });
            if row["runInBackground"] == true {
                d.add(Background);
            }
            if let Some(usage) = row["usage"].as_object() {
                let count = [
                    "inputOther",
                    "inputCacheRead",
                    "inputCacheCreation",
                    "output",
                ]
                .into_iter()
                .filter_map(|k| usage.get(k)?.as_u64())
                .reduce(u64::saturating_add);
                if let Some(count) = count {
                    d.add(Tokens { count });
                }
            }
        }
        if let Some(attempt) = number(&row["failedAttempt"]) {
            d.add(Retry {
                attempt,
                limit: number(&row["maxAttempts"]),
            });
        }
    }
    if let Some(ms) = limit {
        d.add(TimeLimit { ms });
    }
    d.field(mcp(&step.tool), |name| Server { name });
    d
}
