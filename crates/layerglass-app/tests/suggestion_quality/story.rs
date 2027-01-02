//! An evaluation case with fictional files, sessions, and expected suggestions.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::test_mac::Mac;

/// A case named after its file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    #[serde(skip)]
    pub name: String,
    /// A one-sentence description of what the case checks.
    pub checks: String,
    /// The project to review. An absent value includes all projects.
    pub project: Option<String>,
    /// File contents keyed by paths relative to the home folder.
    pub files: BTreeMap<String, String>,
    pub sessions: Vec<Told>,
    /// Expected suggestions. An empty list means the tool should make no suggestions.
    pub expect: Vec<Expected>,
}

/// A session starting at nine in the morning on the specified day.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Told {
    pub project: String,
    pub day: String,
    pub turns: Vec<Turn>,
}

/// One user message and the actions the tool takes next.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Turn {
    pub user: String,
    /// Tool names paired with their commands, paths, or search terms.
    #[serde(default)]
    pub tools: Vec<(String, String)>,
    pub reply: String,
}

/// One expected suggestion.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expected {
    /// Acceptable reasons.
    pub cause: Vec<String>,
    /// Either `project` or `global`.
    pub reach: String,
    pub project: Option<String>,
    /// Files the suggestion may change in the recommended scope. It must change at least one listed
    /// file and leave all unlisted files alone. A trailing slash denotes a directory.
    pub files: Vec<String>,
    /// Passages that must all appear in the evidence.
    pub quotes: Vec<String>,
    /// Passages the suggestion mustn't cite as evidence.
    #[serde(default)]
    pub not_quotes: Vec<String>,
}

/// Reads all cases in name order.
pub fn all(folder: &Path) -> Vec<Case> {
    let mut cases: Vec<Case> = fs::read_dir(folder)
        .expect("cases")
        .map(|entry| {
            let path = entry.expect("case").path();
            let text = fs::read_to_string(&path).expect("case text");
            let mut case: Case =
                serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            case.name = path
                .file_stem()
                .expect("name")
                .to_string_lossy()
                .into_owned();
            case
        })
        .collect();
    cases.sort_by(|a, b| a.name.cmp(&b.name));
    cases
}

impl Case {
    /// Writes files and sessions to the temporary home folder using Claude Code's own session
    /// record format.
    pub fn write(&self, mac: &Mac) {
        for (path, text) in &self.files {
            mac.home(path, text);
        }
        // Claude Code registers previously opened projects in this file. The app uses it to
        // discover projects.
        let projects: Map<_, _> = self
            .sessions
            .iter()
            .map(|session| (mac.path(&session.project).display().to_string(), json!({})))
            .collect();
        mac.home(".claude.json", &json!({ "projects": projects }).to_string());
        for (index, session) in self.sessions.iter().enumerate() {
            let cwd = mac.path(&session.project);
            let mut lines = String::new();
            let mut count = 0;
            let mut row = |kind: &str, content: Value| {
                let (hour, minute) = (9 + count / 60, count % 60);
                count += 1;
                let line = json!({
                    "type": kind, "cwd": cwd, "version": "2.1.358", "gitBranch": "main",
                    "timestamp": format!("{}T{hour:02}:{minute:02}:00.000Z", session.day),
                    "message": {"role": kind, "content": content}
                });
                lines.push_str(&format!("{line}\n"));
            };
            for (number, turn) in session.turns.iter().enumerate() {
                row("user", json!(turn.user));
                for (step, (tool, subject)) in turn.tools.iter().enumerate() {
                    let id = format!("call-{number}-{step}");
                    let field = match tool.as_str() {
                        "Bash" => "command",
                        "Grep" | "Glob" => "pattern",
                        _ => "file_path",
                    };
                    row(
                        "assistant",
                        json!([{"type": "tool_use", "id": id, "name": tool, "input": {field: subject}}]),
                    );
                    row(
                        "user",
                        json!([{"type": "tool_result", "tool_use_id": id, "content": "done"}]),
                    );
                }
                if !turn.reply.is_empty() {
                    row("assistant", json!([{"type": "text", "text": turn.reply}]));
                }
            }
            mac.home(
                &format!(".claude/projects/{}/{index:08}-0000.jsonl", session.project),
                &lines,
            );
        }
    }
}
