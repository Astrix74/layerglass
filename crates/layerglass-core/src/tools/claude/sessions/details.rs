//! Claude Code stores input in the call block and the full result in the reply's toolUseResult. For
//! search counts, see <https://platform.claude.com/docs/en/agent-sdk/typescript#grep>.

use super::hooks;
use crate::model::{StepDetails, StepFact::*, StepKind};
use crate::sessions::{
    Step,
    facts::{json, mcp, number},
    message::string,
};
use serde_json::Value;

/// Extracts only the input for this operation from the reply.
pub(super) fn details(
    step: &Step,
    call: &str,
    result: Option<&str>,
    related: &[String],
) -> StepDetails {
    let mut d = StepDetails::default();
    if step.kind == StepKind::Hook {
        d.hooks.extend(hooks::runs(&json(call)));
    }
    for line in related {
        hooks::append(&mut d.hooks, &json(line));
    }
    let row = json(call);
    let result = result.map(json).unwrap_or_default();
    let output = &result["toolUseResult"];
    let args = &row["message"]["content"][step.block]["input"];
    match step.kind {
        StepKind::Command => {
            let folder = if row["cwd"].is_string() {
                &row["cwd"]
            } else {
                &result["cwd"]
            };
            d.command(
                &args["description"],
                folder,
                args["timeout"]
                    .as_u64()
                    .or(output["timedOutAfterMs"].as_u64()),
                args["run_in_background"] == true
                    || output["backgroundTaskId"].is_string()
                    || output["backgroundedByUser"] == true,
            );
            if let Some(on) = result["sandboxed"].as_bool().or(row["sandboxed"].as_bool()) {
                d.add(Sandbox { on });
            }
            // A command that continues in the background after the time limit hasn't been
            // interrupted.
            if output["timedOutAfterMs"].is_number() && !output["backgroundTaskId"].is_string() {
                d.add(TimedOut);
            }
            d.field(
                output["exitMeaning"]
                    .as_str()
                    .or(output["returnCodeInterpretation"].as_str()),
                |text| ExitMeaning { text },
            );
            for path in [
                &output["persistedOutputPath"],
                &output["backgroundOutputPath"],
            ] {
                d.field(path.as_str(), |path| SavedOutput { path });
            }
        }
        StepKind::Read => {
            let file = &output["file"];
            if let (Some(first), Some(count)) =
                (number(&file["startLine"]), number(&file["numLines"]))
            {
                d.add(Lines {
                    first,
                    count,
                    total: number(&file["totalLines"]),
                });
            }
            if let Some(bytes) = file["originalSize"].as_u64() {
                d.add(Size { bytes });
            }
        }
        StepKind::Search => {
            d.found(
                number(&output["numMatches"])
                    .or(number(&output["totalMatches"]))
                    .or_else(|| length(&output["matches"])),
                number(&output["totalFiles"]).or(number(&output["numFiles"])),
            );
            if output["timedOut"] == true {
                d.add(TimedOut);
            }
            if output["truncated"] == true
                || output["stoppedByMessage"] == true
                || ["Files", "Lines"].iter().any(|s| {
                    number(&output[format!("total{s}")])
                        .zip(number(&output[format!("num{s}")]))
                        .is_some_and(|(total, n)| total > n)
                })
            {
                d.add(Truncated);
            }
        }
        StepKind::Web => {
            if let Some(code) = number(&output["code"]) {
                d.add(Http {
                    code,
                    text: string(&output["codeText"]).into(),
                });
            }
            if let Some(bytes) = output["bytes"].as_u64() {
                d.add(Size { bytes });
            }
            if let Some(results) = output["results"].as_array() {
                let count = results
                    .iter()
                    .filter_map(|r| length(&r["content"]))
                    .reduce(u32::saturating_add);
                d.found(count.or_else(|| length(&output["results"])), None);
            }
        }
        StepKind::Subagent => {
            d.field(
                output["agentType"]
                    .as_str()
                    .or(args["subagent_type"].as_str()),
                |name| Agent { name },
            );
            d.field(
                output["resolvedModel"].as_str().or(args["model"].as_str()),
                |name| Model { name },
            );
            if let Some(count) = output["totalTokens"].as_u64() {
                d.add(Tokens { count });
            }
            if let Some(count) = number(&output["totalToolUseCount"]) {
                d.add(Operations { count });
            }
            if args["run_in_background"] == true {
                d.add(Background);
            }
        }
        StepKind::Mcp => d.field(
            result["attributionMcpServer"]
                .as_str()
                .or(row["attributionMcpServer"].as_str())
                .or_else(|| mcp(&step.tool)),
            |name| Server { name },
        ),
        StepKind::Compaction => {
            let c = &row["compactMetadata"];
            d.compact(&c["trigger"], &c["preTokens"], &c["postTokens"]);
        }
        StepKind::ServiceError => {
            if let Some(attempt) = number(&row["retryAttempt"]) {
                d.add(Retry {
                    attempt,
                    limit: number(&row["maxRetries"]),
                });
            }
        }
        StepKind::Notice => d.field(row["fallbackModel"].as_str(), |name| Model { name }),
        _ => {}
    }
    d
}

/// Returns the length of an actual array. A missing array doesn't count as zero items.
fn length(value: &Value) -> Option<u32> {
    value.as_array()?.len().try_into().ok()
}
