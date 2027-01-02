//! Session changes, service errors, and server connection status. Parses only attachments and
//! system records needed for display.

use super::{hooks, records::Row};
use crate::model::{PartKind, StepKind};
use crate::sessions::{
    Index, Part, Span, Step,
    facts::json,
    message::{string, text_step},
};
use serde_json::Value;

/// Preserves the original positions of summaries, errors, and notices in the transcript.
pub(super) fn system(
    row: &Row,
    line: &str,
    when: Option<i64>,
    at: Span,
    index: &mut Index,
    stops: &mut hooks::Stops,
) {
    match row.subtype.as_ref().map_or("", |s| &s.0) {
        "compact_boundary" => {
            let mut step = Step::new(StepKind::Compaction, "", when, at);
            step.duration = row.compact_metadata.as_ref().and_then(|c| c.duration_ms);
            step.has_content = true;
            index.step(step);
        }
        "turn_duration" => index.worked(json(line)["durationMs"].as_u64()),
        "stop_hook_summary" => hooks::record(&json(line), when, at, index, stops),
        "api_error" | "model_refusal_fallback" | "informational" => {
            let value = json(line);
            let kind = if value["subtype"] == "api_error" {
                StepKind::ServiceError
            } else {
                StepKind::Notice
            };
            let mut step = text_step(kind, body(&value), when, at, 0);
            step.has_content = true;
            index.step(step);
        }
        _ => {}
    }
}

/// Uses the original model name to identify the previous model when a switch has no message text.
fn body(row: &Value) -> &str {
    row["error"]["message"]
        .as_str()
        .or(row["error"]["formatted"].as_str())
        .or(row["content"].as_str())
        .or(row["originalModel"].as_str())
        .unwrap_or_default()
}

/// Shows additional hook text or the server's formatted error message when expanded.
pub(super) fn parts(line: &str) -> Vec<Part> {
    let row = json(line);
    let text = match row.get("attachment") {
        Some(hook) => hooks::words(hook),
        None => row["error"]["formatted"]
            .as_str()
            .unwrap_or_else(|| body(&row))
            .to_owned(),
    };
    Part::text(PartKind::Prose, text).into_iter().collect()
}

/// A pending server connection doesn't yet count as a failure. A successful tool call can also
/// clear a previously recorded failure.
pub(super) fn servers(row: &Value, index: &mut Index) {
    for (key, issue) in [
        ("failedMcpServers", Some(false)),
        ("needsAuthMcpServers", Some(true)),
        ("connectedMcpServers", None),
    ] {
        for server in row[key].as_array().into_iter().flatten() {
            let name = server
                .as_str()
                .or(server["name"].as_str())
                .unwrap_or_default();
            index.server(name, issue, string(&server["error"]));
        }
    }
}

/// [Pull requests created by Claude
/// Code](https://code.claude.com/docs/en/common-workflows#create-pull-requests) during the session.
/// The record fields are undocumented, and `prUrl` comes from local records. Accepts only HTTPS
/// URLs and excludes forms that could contain credentials.
pub(super) fn linked(row: &Value, index: &mut Index) {
    let url = string(&row["prUrl"]);
    if url.starts_with("https://")
        && !url.contains(['@', '?', '#', '\\'])
        && !url.contains(char::is_whitespace)
    {
        crate::sessions::index::remember(&mut index.info.links, url);
    }
}
