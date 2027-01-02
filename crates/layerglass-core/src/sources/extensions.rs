//! Reads the beginning and front matter of extension files and determines which declarations with
//! the same name take effect. Each tool sets the order.
use super::{
    Discovery,
    declarations::{Origin, State::*, described},
};
use crate::model::declaration::Reason;
use crate::{format::markdown, sources::text};
use std::rc::Rc;

/// Checks only the start of the extension file to avoid reading the entire body for a display name.
pub(super) const HEADER_BYTES: usize = 4096;

/// The beginning of a Markdown file and its front matter. Rules read individual fields. The body
/// stays out of the report.
pub(crate) struct FrontMatter {
    /// The opening text used to calculate line numbers.
    raw: String,
    /// Parsed fields. Absent if there's no front matter or it doesn't end within the range read.
    pub node: Option<crate::format::json::Node>,
    /// An opening delimiter has no matching closing delimiter within the range read.
    pub unclosed: bool,
}

impl FrontMatter {
    /// The line containing the field name, starting at 1.
    pub(crate) fn line(&self, key: &str) -> Option<u32> {
        let members = self.node.as_ref()?.members()?;
        let at = members.iter().find(|m| m.name == key)?.name_at.start;
        let before = &self.raw.as_bytes()[..at];
        Some(before.iter().filter(|&&b| b == b'\n').count() as u32 + 1)
    }
}

impl Discovery<'_> {
    /// Checks file identity and reads the beginning of the file within the shared read budget. The
    /// second value indicates whether unread content remains. Returns no result if the read fails
    /// or the text isn't UTF-8.
    pub(crate) fn opening(&mut self, i: usize) -> Option<(String, bool)> {
        let reg = self.catalog.registry[i].as_ref()?;
        if self.budget == 0 {
            self.catalog.incomplete = true;
            return None;
        }
        let head = match self.observed.head(reg) {
            Some(head) => head,
            None => {
                // Check the version before and after reading. Content replaced mid-read can't count
                // as the registered version.
                let head = if reg.current() {
                    Rc::from(text::read_start(&reg.stamp.real, HEADER_BYTES)?)
                } else {
                    self.catalog.incomplete = true;
                    return None;
                };
                if !reg.current() {
                    self.catalog.incomplete = true;
                    return None;
                }
                self.observed.keep_head(reg, &head);
                head
            }
        };
        // Reusing a previous read still counts against this project's budget. Use only the
        // beginning if the remaining budget falls short.
        let bytes = &head[..head.len().min(self.budget as usize)];
        self.budget -= bytes.len() as u64;
        // Keep a valid prefix only if the read budget cut off the last character. Invalid bytes in
        // the middle or an incomplete ending in the file itself invalidate the declaration. Charge
        // the actual bytes read either way.
        let raw = match std::str::from_utf8(bytes) {
            Ok(raw) => raw,
            Err(error) if error.error_len().is_none() && reg.stamp.size > bytes.len() as u64 => {
                std::str::from_utf8(&bytes[..error.valid_up_to()]).ok()?
            }
            Err(_) => return None,
        };
        Some((raw.to_owned(), reg.stamp.size > bytes.len() as u64))
    }

    /// Parses front matter as YAML and records its description for the list. Returns no result if
    /// the file can't be read or the front matter can't be parsed.
    pub(crate) fn front_matter(&mut self, i: usize) -> Option<FrontMatter> {
        let (raw, _) = self.opening(i)?;
        let node = markdown::parse(&raw).transpose().ok()?;
        self.catalog.files[i].description = node
            .as_ref()
            .and_then(|node| described(node.get("description")?.as_str()?));
        Some(FrontMatter {
            unclosed: node.is_none()
                && raw
                    .lines()
                    .next()
                    .is_some_and(|line| line.trim_end() == "---"),
            node,
            raw,
        })
    }

    /// Selects the last declaration of each name and marks the rest as overridden by it. Later
    /// entries in the tool's order take precedence. Entries pointing to the same file have
    /// identical content and don't override each other.
    pub(crate) fn adopt_last(&mut self, group: &[Origin]) {
        let Some((&winner, lower)) = group.split_last() else {
            return;
        };
        for &item in lower {
            if item.file != winner.file && self.same_file(item.file, winner.file) {
                continue;
            }
            self.fact(item)
                .set(Overridden, Reason::HigherPriority, Some(winner.file));
            self.fact(winner)
                .set(Selected, Reason::HigherPriority, Some(item.file));
        }
    }

    /// Checks whether two entries point to the same underlying file. Treats unreadable files as
    /// distinct because their identity can't be verified.
    pub(crate) fn same_file(&self, a: usize, b: usize) -> bool {
        let identity = |i: usize| {
            self.catalog.registry[i]
                .as_ref()
                .map(|reg| reg.stamp.identity())
        };
        identity(a).is_some_and(|id| Some(id) == identity(b))
    }
}
