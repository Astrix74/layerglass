//! Reads front matter for skills, agents and plugin commands, checks it against Kimi's rules and
//! extracts names and descriptions. For skills, see
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/skill/catalog/parser.ts>.
//! For agents, see
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/project/projectAgentProfileLoader/internal/agentFile.ts>.
use crate::format::{
    json::{Json, LineIndex, Node},
    yaml,
};
use crate::sources::{Discovery, declarations::described};
use std::collections::HashSet;

const FENCE: &str = "---";

/// Maximum characters to take from the first line of the body when the description is missing.
const DESCRIPTION_LENGTH: usize = 240;

/// A valid skill or agent.
pub(super) struct Declared {
    pub name: String,
    /// The line containing the name, absent if the name comes from the filename.
    pub line: Option<u32>,
    /// Whether a skill allows child skills in its directory or an agent can replace a built-in
    /// agent with the same name.
    pub flag: bool,
    pub skill: Option<super::invocation::Skill>,
}

/// The result of reading one file.
pub(super) enum Reading {
    Valid(Declared),
    /// Kimi skips the file because its format is invalid. Includes the line with the error.
    Invalid(Option<u32>),
    /// The file is unreadable or its front matter extends beyond the read limit, so validity is
    /// unknown.
    Unclear,
}

/// The opening content of a file.
enum Front<'a> {
    /// The file has no front matter. All its text belongs to the body.
    Missing(&'a str),
    Present(Node, &'a str),
    /// A missing closing delimiter or invalid YAML, with the line where the error occurs.
    Broken(u32),
    /// No closing delimiter appeared within the read limit.
    Unfinished,
}

/// Separates the front matter from the body. `more` indicates that some content remains unread.
fn split(text: &str, more: bool) -> Front<'_> {
    let bare = |line: &str| line.trim().trim_start_matches('\u{feff}') == FENCE;
    let mut rows = text.split_inclusive('\n');
    let Some(first) = rows.next().filter(|line| bare(line)) else {
        return Front::Missing(text);
    };
    let start = first.len();
    let mut at = start;
    for row in rows {
        if row.trim() == FENCE {
            // Trim leading and trailing whitespace before parsing.
            let inner = &text[start..at];
            let lead = inner.len() - inner.trim_start().len();
            return match yaml::parse(inner.trim(), start + lead) {
                Ok(node) if repeated(&node) => Front::Broken(1),
                Ok(node) => Front::Present(node, &text[at + row.len()..]),
                Err(error) => Front::Broken(LineIndex::new(text).line(error.at)),
            };
        }
        at += row.len();
    }
    if more {
        Front::Unfinished
    } else {
        Front::Broken(1)
    }
}

/// Whether any object contains duplicate keys. Kimi's parser treats duplicates as an error.
fn repeated(node: &Node) -> bool {
    match &node.value {
        Json::Object(members) => {
            let mut names = HashSet::new();
            members
                .iter()
                .any(|member| !names.insert(&member.name) || repeated(&member.value))
        }
        Json::Array(items) => items.iter().any(repeated),
        _ => false,
    }
}

/// The text after trimming leading and trailing whitespace. Returns no result for whitespace alone
/// or values of other types.
fn text(node: Option<&Node>) -> Option<&str> {
    let text = node?.as_str()?.trim();
    (!text.is_empty()).then_some(text)
}

/// Whether the field is missing or explicitly null.
fn absent(node: Option<&Node>) -> bool {
    node.is_none_or(|node| matches!(node.value, Json::Null))
}

/// Reads a skill. `packaged` indicates a directory's `SKILL.md`. `fallback` is the filename to use
/// when the name is missing.
pub(super) fn skill(
    scan: &mut Discovery<'_>,
    file: usize,
    packaged: bool,
    fallback: &str,
) -> Reading {
    let Some((raw, more)) = scan.opening(file) else {
        return Reading::Unclear;
    };
    let (node, body) = match split(&raw, more) {
        // A skill in its own directory requires front matter. A standalone file can consist
        // entirely of body text.
        Front::Missing(_) if packaged => return Reading::Invalid(Some(1)),
        Front::Missing(body) => (None, body),
        Front::Present(node, body) => (Some(node), body),
        Front::Broken(line) => return Reading::Invalid(Some(line)),
        Front::Unfinished => return Reading::Unclear,
    };
    let lines = Lines::new(&raw, node.as_ref());
    if node.as_ref().is_some_and(|node| node.members().is_none()) {
        return Reading::Invalid(Some(1));
    }
    let get = |key: &str| node.as_ref().and_then(|node| node.get(key));
    let kind = get("type");
    let supported = ["prompt", "inline", "flow", "reference"];
    if kind.is_some() && !text(kind).is_some_and(|kind| supported.contains(&kind)) {
        return Reading::Invalid(lines.of("type"));
    }
    let name = text(get("name"));
    let description = text(get("description"));
    if packaged && name.is_none() {
        return Reading::Invalid(lines.of("name").or(Some(1)));
    }
    if packaged && description.is_none() {
        return Reading::Invalid(lines.of("description").or(Some(1)));
    }
    let on = |node: Option<&Node>| node.is_some_and(|node| matches!(node.value, Json::Bool(true)));
    let nested = ["has-sub-skill", "hasSubSkill"].iter().any(|key| {
        let inner = get("metadata").and_then(|metadata| metadata.get(key));
        on(get(key)) || on(inner)
    });
    let declared = Declared {
        name: name.unwrap_or(fallback).to_owned(),
        line: name.and_then(|_| lines.of("name")),
        flag: nested,
        skill: Some(super::invocation::Skill::read(text(kind), node.as_ref())),
    };
    describe(scan, file, description, body);
    Reading::Valid(declared)
}

/// Records the description shown in the list. Uses the first line of the body if `description` is
/// missing.
fn describe(scan: &mut Discovery<'_>, file: usize, description: Option<&str>, body: &str) {
    let first = body.lines().map(str::trim).find(|line| !line.is_empty());
    let shown = description
        .map(str::to_owned)
        .or_else(|| first.map(|line| line.chars().take(DESCRIPTION_LENGTH).collect()));
    scan.catalog.files[file].description = shown.as_deref().and_then(described);
}

/// Reads a plugin command. Front matter is optional. `fallback` supplies the name when none is
/// specified.
/// <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/plugin/app/commands.ts>
pub(super) fn command(scan: &mut Discovery<'_>, file: usize, fallback: &str) -> Reading {
    let Some((raw, more)) = scan.opening(file) else {
        return Reading::Unclear;
    };
    let (node, body) = match split(&raw, more) {
        Front::Missing(body) => (None, body),
        Front::Present(node, body) => (Some(node), body),
        Front::Broken(line) => return Reading::Invalid(Some(line)),
        Front::Unfinished => return Reading::Unclear,
    };
    let lines = Lines::new(&raw, node.as_ref());
    let get = |key: &str| text(node.as_ref().and_then(|node| node.get(key)));
    let name = get("name");
    let declared = Declared {
        name: name.unwrap_or(fallback).to_owned(),
        line: name.and_then(|_| lines.of("name")),
        flag: false,
        skill: None,
    };
    describe(scan, file, get("description"), body);
    Reading::Valid(declared)
}

/// Whether a skill allows child skills in its directory. Kimi skips subdirectories if the skill
/// doesn't allow children or is itself invalid.
pub(super) fn has_sub_skills(scan: &mut Discovery<'_>, file: usize) -> bool {
    scan.catalog.files[file].problem.is_none()
        && matches!(skill(scan, file, true, ""), Reading::Valid(skill) if skill.flag)
}

/// Reads an agent. `fallback` is the filename to use when the name is missing.
pub(super) fn agent(scan: &mut Discovery<'_>, file: usize, fallback: &str) -> Reading {
    let Some((raw, more)) = scan.opening(file) else {
        return Reading::Unclear;
    };
    let (node, body) = match split(&raw, more) {
        Front::Missing(_) => return Reading::Invalid(Some(1)),
        Front::Present(node, body) => (node, body),
        Front::Broken(line) => return Reading::Invalid(Some(line)),
        Front::Unfinished => return Reading::Unclear,
    };
    if node.members().is_none() {
        return Reading::Invalid(Some(1));
    }
    let lines = Lines::new(&raw, Some(&node));
    let written = node.get("name");
    let name = text(written).unwrap_or(fallback);
    let typed = absent(written) || written.is_some_and(|name| name.as_str().is_some());
    if !typed || !is_agent_name(name) {
        return Reading::Invalid(lines.of("name").or(Some(1)));
    }
    let Some(description) = text(node.get("description")) else {
        return Reading::Invalid(lines.of("description").or(Some(1)));
    };
    let replaces = node.get("override");
    if !absent(replaces) && !replaces.is_some_and(|on| matches!(on.value, Json::Bool(_))) {
        return Reading::Invalid(lines.of("override"));
    }
    for key in ["tools", "disallowedTools", "subagents"] {
        let list = node.get(key);
        let valid = list.is_none_or(|list| match &list.value {
            Json::Null | Json::String(_) => true,
            Json::Array(items) => items.iter().all(|item| text(Some(item)).is_some()),
            _ => false,
        });
        if !valid {
            return Reading::Invalid(lines.of(key));
        }
    }
    if body.trim().is_empty() {
        // The body supplies the agent's prompt and can't be empty.
        return if more {
            Reading::Unclear
        } else {
            Reading::Invalid(None)
        };
    }
    let declared = Declared {
        name: name.to_owned(),
        line: text(written).and_then(|_| lines.of("name")),
        flag: replaces.is_some_and(|on| matches!(on.value, Json::Bool(true))),
        skill: None,
    };
    let description = described(description);
    scan.catalog.files[file].description = description;
    Reading::Valid(declared)
}

/// Agent names consist of lowercase letters and digits in segments separated by single hyphens.
fn is_agent_name(name: &str) -> bool {
    name.split('-').all(|part| {
        !part.is_empty()
            && part
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    })
}

/// Converts front matter field positions to line numbers.
struct Lines<'a> {
    index: LineIndex<'a>,
    /// The front matter. Without it, no field lookup succeeds.
    node: Option<&'a Node>,
}

impl<'a> Lines<'a> {
    /// `raw` is the full text that positions in `node` refer to.
    fn new(raw: &'a str, node: Option<&'a Node>) -> Self {
        Self {
            index: LineIndex::new(raw),
            node,
        }
    }

    /// The line containing the field name.
    fn of(&self, key: &str) -> Option<u32> {
        let member = self.node?.members()?.iter().find(|m| m.name == key)?;
        Some(self.index.line(member.name_at.start))
    }
}
