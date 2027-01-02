//! Reads YAML front matter for rules, skills, and agents. See
//! <https://antigravity.google/docs/rules/> and <https://antigravity.google/docs/skills/>.
use crate::format::{
    json::{Json, LineIndex, Node},
    markdown,
};
use crate::sources::Discovery;

const FENCE: &str = "---";

/// The result of reading one file.
pub(super) enum Reading {
    /// No front matter. The entire file is body text.
    Missing,
    Present(Header),
    /// Malformed front matter, with the line containing the error.
    Invalid(u32),
    /// The file can't be read or the front matter extends beyond the read range, leaving the result
    /// unconfirmed.
    Unclear,
}

/// Fields in the front matter.
pub(super) struct Header {
    /// The opening text without the byte order mark, used to calculate line numbers.
    text: String,
    node: Node,
}

/// Reads front matter from the start of a file.
pub(super) fn read(scan: &mut Discovery<'_>, file: usize) -> Reading {
    let Some((raw, more)) = scan.opening(file) else {
        return Reading::Unclear;
    };
    let text = raw.strip_prefix('\u{feff}').unwrap_or(&raw).to_owned();
    if text
        .lines()
        .next()
        .is_none_or(|line| line.trim_end() != FENCE)
    {
        return Reading::Missing;
    }
    match markdown::parse(&text) {
        Some(Ok(node)) if node.members().is_some() => Reading::Present(Header { text, node }),
        Some(Ok(_)) => Reading::Invalid(1),
        Some(Err(error)) => Reading::Invalid(LineIndex::new(&text).line(error.at)),
        None if more => Reading::Unclear,
        None => Reading::Invalid(1),
    }
}

impl Header {
    /// Returns a field's text, preserving numbers and Booleans as written. Returns no result for
    /// blank text or other types.
    pub(super) fn text(&self, key: &str) -> Option<String> {
        let text = match &self.node.get(key)?.value {
            Json::String(text) | Json::Number(text) => text.trim().to_owned(),
            Json::Bool(on) => on.to_string(),
            _ => return None,
        };
        (!text.is_empty()).then_some(text)
    }

    /// Uses the documented default for a Boolean field only when the field is absent.
    pub(super) fn flag(
        &self,
        key: &'static str,
        default: bool,
        fields: &mut Vec<&'static str>,
    ) -> Option<bool> {
        let Some(node) = self.node.get(key) else {
            return Some(default);
        };
        fields.push(key);
        match node.value {
            Json::Bool(on) => Some(on),
            _ => None,
        }
    }

    /// The line containing the field, starting at 1.
    pub(super) fn line(&self, key: &str) -> Option<u32> {
        let members = self.node.members()?;
        let member = members.iter().rev().find(|member| member.name == key)?;
        Some(LineIndex::new(&self.text).line(member.name_at.start))
    }
}
