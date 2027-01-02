//! Maps Claude Code's built-in tools to step kinds, chooses the argument for the title, and
//! identifies changed files from the results. For tool names, see
//! <https://code.claude.com/docs/en/tools-reference>.

use serde::Deserialize;
use serde_json::value::RawValue;

use super::reader::change;
use super::records::{Block, Text};
use crate::model::StepKind;
use crate::sessions::index::Change;

/// How a call appears on the timeline.
pub(super) struct ToolUse {
    pub kind: StepKind,
    pub title: String,
}

/// Tool argument fields that can supply the title.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Input<'a> {
    #[serde(borrow)]
    command: Option<Text<'a>>,
    #[serde(borrow)]
    file_path: Option<Text<'a>>,
    #[serde(borrow)]
    notebook_path: Option<Text<'a>>,
    #[serde(borrow)]
    pattern: Option<Text<'a>>,
    #[serde(borrow)]
    query: Option<Text<'a>>,
    #[serde(borrow)]
    url: Option<Text<'a>>,
    #[serde(borrow)]
    description: Option<Text<'a>>,
    #[serde(borrow)]
    skill: Option<Text<'a>>,
    #[serde(borrow)]
    questions: Vec<Question<'a>>,
}

/// One question for the user.
#[derive(Deserialize)]
struct Question<'a> {
    #[serde(borrow, default)]
    question: Text<'a>,
}

/// Classifies calls by tool name. Groups unregistered tools under "Other tool" and uses the most
/// informative argument as the title.
pub(super) fn describe(block: &Block) -> ToolUse {
    let name = block.name.as_ref().map_or("", |n| &n.0);
    let input: Input = block
        .input
        .and_then(|input| serde_json::from_str(input.get()).ok())
        .unwrap_or_default();
    let kind = match name {
        "Read" | "NotebookRead" => StepKind::Read,
        "Grep" | "Glob" | "LS" | "LSP" | "ToolSearch" => StepKind::Search,
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => StepKind::Edit,
        "Bash" | "PowerShell" => StepKind::Command,
        "WebFetch" | "WebSearch" | "web_fetch" | "web_search" => StepKind::Web,
        "Agent" | "Task" => StepKind::Subagent,
        _ if name.starts_with("mcp__") => StepKind::Mcp,
        _ => StepKind::Other,
    };
    let title = match kind {
        StepKind::Subagent => [&input.description, &None, &None],
        StepKind::Read | StepKind::Edit => [&input.file_path, &input.notebook_path, &None],
        StepKind::Command => [&input.command, &None, &None],
        _ => [&input.pattern, &input.query, &input.url],
    }
    .into_iter()
    .chain([&input.skill, &input.description, &input.file_path])
    .flatten()
    .map(|text| text.0.to_string())
    .next()
    .or_else(|| Some(input.questions.first()?.question.0.to_string()));
    ToolUse {
        kind,
        title: title.unwrap_or_default(),
    }
}

/// Reads the exit code from a prefix such as `Exit code 1` or `Error: Exit code 1`.
pub(super) fn exit_code(output: &str) -> Option<i32> {
    let text = output.strip_prefix("Error: ").unwrap_or(output);
    let digits = text.strip_prefix("Exit code ")?;
    let end = digits
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(digits.len());
    digits[..end].parse().ok()
}

/// Structured call results used for timing, status, file reads and changes, subagents, and skills.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Outcome<'a> {
    pub interrupted: bool,
    pub duration_ms: Option<u64>,
    pub duration_seconds: Option<f64>,
    pub total_duration_ms: Option<u64>,
    pub timed_out_after_ms: Option<u64>,
    pub background_task_id: Option<String>,
    pub exit_code: Option<i32>,
    pub agent_type: Option<String>,
    pub command_name: Option<String>,
    pub success: Option<bool>,
    #[serde(borrow)]
    pub file: Option<&'a RawValue>,
    pub agent_id: Option<String>,
    /// The file changed by the editing tool. Read results put the path under `file`, so reads can't
    /// be mistaken for edits.
    file_path: Option<String>,
    /// The value `create` indicates a new file.
    #[serde(rename = "type", borrow)]
    kind: Option<Text<'a>>,
    #[serde(borrow)]
    content: Option<&'a RawValue>,
    #[serde(borrow)]
    structured_patch: Option<Vec<Hunk<'a>>>,
    /// Files changed indirectly by a command.
    #[serde(borrow)]
    bash_edit_diff: Option<Edits<'a>>,
}

/// A contiguous section of a diff.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Hunk<'a> {
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
    #[serde(borrow)]
    pub lines: Vec<Text<'a>>,
}

/// All files changed by a command. The `files` list limits the number of entries. Only paths are
/// available for the rest.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Edits<'a> {
    #[serde(borrow)]
    files: Vec<Edited<'a>>,
    changed_files: Vec<String>,
    created_files: Vec<String>,
    deleted_files: Vec<String>,
}

/// One file changed by a command.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Edited<'a> {
    file_path: String,
    #[serde(borrow)]
    hunks: Vec<Hunk<'a>>,
    created: bool,
    deleted: bool,
}

impl<'a> Outcome<'a> {
    /// Treats the information as missing if the result isn't an object or the field types have
    /// changed.
    pub(super) fn read(result: Option<&'a RawValue>) -> Self {
        result
            .and_then(|r| serde_json::from_str(r.get()).ok())
            .unwrap_or_default()
    }

    /// Pairs file paths with the diffs recorded for edits and commands.
    pub(super) fn diffs(&self) -> Vec<(&str, &[Hunk<'a>])> {
        let edited = self
            .file_path
            .as_deref()
            .zip(self.structured_patch.as_deref());
        let by_command = self.bash_edit_diff.iter().flat_map(|e| &e.files);
        edited
            .into_iter()
            .chain(by_command.map(|file| (&*file.file_path, &*file.hunks)))
            .collect()
    }

    /// When the editing tool creates a file, there's no diff. All its content is new.
    pub(super) fn written(&self) -> Option<(&str, String)> {
        let path = self.file_path.as_deref()?;
        if !self.created() {
            return None;
        }
        Some((path, serde_json::from_str(self.content?.get()).ok()?))
    }

    /// Whether the editing tool created a file.
    fn created(&self) -> bool {
        self.kind.as_ref().is_some_and(|kind| kind.0 == "create")
    }

    /// The number of lines added and removed in each changed file.
    pub(super) fn changes(&self) -> Vec<Change> {
        let count = |path: &str, hunks: &[Hunk], created, deleted| {
            let mut total = change(path, &[], created, deleted);
            for hunk in hunks {
                let part = change(path, &hunk.lines, created, deleted);
                total.added += part.added;
                total.removed += part.removed;
            }
            total
        };
        let mut out = Vec::new();
        if let (Some(path), Some(hunks)) = (&self.file_path, &self.structured_patch) {
            let mut edited = count(path, hunks, self.created(), false);
            if let Some((_, text)) = self.written() {
                edited.added = text.lines().count().try_into().unwrap_or(u32::MAX);
            }
            out.push(edited);
        }
        let Some(edits) = &self.bash_edit_diff else {
            return out;
        };
        for file in &edits.files {
            out.push(count(
                &file.file_path,
                &file.hunks,
                file.created,
                file.deleted,
            ));
        }
        for path in &edits.changed_files {
            if !out.iter().any(|known| known.path == *path) {
                let (created, deleted) = (
                    edits.created_files.contains(path),
                    edits.deleted_files.contains(path),
                );
                out.push(change(path, &[], created, deleted));
            }
        }
        out
    }
}
