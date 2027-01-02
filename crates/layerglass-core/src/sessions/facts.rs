//! Converts recorded values with clear units and meanings into step facts. Skips empty values and
//! out-of-range numbers.

use crate::model::{StepDetails, StepFact};
use serde_json::Value;

/// Reads additional structured fields. Malformed input leaves steps already read intact.
pub(crate) fn json(line: &str) -> Value {
    serde_json::from_str(line).unwrap_or_default()
}

/// Line counts, file counts, and status codes can't be negative.
pub(crate) fn number(value: &Value) -> Option<u32> {
    value.as_u64()?.try_into().ok()
}

/// The MCP server explicitly identified in the tool name.
pub(crate) fn mcp(name: &str) -> Option<&str> {
    name.strip_prefix("mcp__")?.split_once("__").map(|p| p.0)
}

impl StepDetails {
    /// The same fact can appear in both the input and the result.
    pub(crate) fn add(&mut self, fact: StepFact) {
        if !self.facts.contains(&fact) {
            self.facts.push(fact);
        }
    }

    /// Extracts a nonempty text field.
    pub(crate) fn field(&mut self, value: Option<&str>, fact: impl FnOnce(String) -> StepFact) {
        if let Some(s) = value.filter(|v| !v.trim().is_empty()) {
            self.add(fact(s.to_owned()));
        }
    }

    /// The command description, working directory, time limit, and background flag.
    pub(crate) fn command(
        &mut self,
        purpose: &Value,
        folder: &Value,
        limit: Option<u64>,
        background: bool,
    ) {
        self.field(purpose.as_str(), |text| StepFact::Purpose { text });
        self.field(folder.as_str(), |path| StepFact::Folder { path });
        if let Some(ms) = limit {
            self.add(StepFact::TimeLimit { ms });
        }
        if background {
            self.add(StepFact::Background);
        }
    }

    /// Counts files found separately from matches.
    pub(crate) fn found(&mut self, matches: Option<u32>, files: Option<u32>) {
        if matches.is_some() || files.is_some() {
            self.add(StepFact::Found { matches, files });
        }
    }

    /// Shows whether compaction was automatic only when the tool specifies the trigger.
    pub(crate) fn compact(&mut self, trigger: &Value, before: &Value, after: &Value) {
        if let Some(before) = before.as_u64() {
            self.add(StepFact::Context {
                before,
                after: after.as_u64(),
            });
        }
        if let Some("auto" | "manual") = trigger.as_str() {
            self.add(StepFact::Automatic {
                on: trigger == "auto",
            });
        }
    }
}
