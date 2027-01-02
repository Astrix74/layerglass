//! Codex matches individual skill switches by name or resolved path. The last match wins. Version
//! 0.172 reads the user layer and session startup arguments. A disk scan can confirm only the user
//! layer. The switch for all bundled skills uses the merged configuration. Based on
//! <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/skills_config.rs>.

use std::path::{Path, PathBuf};

use crate::format::json::{Json, Node};
use crate::fs::paths::{self, Roots};
use crate::model::{Use, UseHow, UseState};
use crate::reading::Builder;
use crate::tools::codex::config::Effective;

/// The switch for all bundled skills. Trusted project configuration can override it.
const BUNDLED_SWITCH: [&str; 3] = ["skills", "bundled", "enabled"];

/// Whether the merged configuration disables all bundled skills. They default to enabled. If
/// administrator requirements or configuration can't be read or the value isn't boolean, leaves the
/// state undecided and treats the group as enabled.
pub(super) fn bundled_off(effective: &Effective) -> bool {
    let files = effective.files;
    if files.requirements_unknown() || files.config_unreadable_for("skills") {
        return false;
    }
    let switch = effective.resolved().and_then(|value| {
        BUNDLED_SWITCH
            .iter()
            .try_fold(value, |value, key| value.get(key))
    });
    switch.and_then(|value| value.boolean()) == Some(false)
}

/// A rule accepts exactly one selector, either a name or a path.
enum Selector {
    /// Applies to all skills with this name.
    Name(String),
    /// Canonicalizes the path first so different symbolic links can identify the same instruction
    /// file.
    File(PathBuf),
}

/// A single switch in the user's settings. Retains switches in source order, including those that
/// explicitly enable skills.
pub(super) struct SkillRule {
    target: Selector,
    pub(super) enabled: bool,
    /// Masked display text and the ID of the file containing the switch.
    pub(super) source: Use,
}

impl SkillRule {
    /// The report uses the last match by name or canonical path.
    pub(super) fn matches(&self, name: &str, real: &Path) -> bool {
        match &self.target {
            Selector::Name(written) => written == name,
            Selector::File(file) => file == real,
        }
    }
}

/// The native runtime reads individual switches from the user layer. Project configuration affects
/// the group switch `bundled.enabled` only and plays no part in selecting individual skills.
pub(super) fn skill_rules(roots: &Roots, effective: &Effective, b: &Builder) -> Vec<SkillRule> {
    let Some(file) = &effective.files.user else {
        return Vec::new();
    };
    let opened = b.open(file);
    let Some(read) = opened.as_ref().and_then(|opened| opened.json()) else {
        return Vec::new();
    };
    let Some(Json::Array(entries)) = read
        .node
        .get("skills")
        .and_then(|s| s.get("config"))
        .map(|node| &node.value)
    else {
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|entry| {
            let (target, written) = match (entry.get("path"), entry.get("name")) {
                (Some(path), None) => {
                    let raw = path.as_str()?;
                    let absolute = roots.resolve(raw, Path::new(read.key).parent()?);
                    (Selector::File(paths::follow(&absolute)?), path)
                }
                (None, Some(name)) => {
                    let text = Node::as_str(name)?.trim();
                    if text.is_empty() {
                        return None;
                    }
                    (Selector::Name(text.to_owned()), name)
                }
                _ => return None,
            };
            let Json::Bool(enabled) = entry.get("enabled")?.value else {
                return None;
            };
            Some(SkillRule {
                target,
                enabled,
                source: Use {
                    problem: None,
                    written: None,
                    how: UseHow::Switch,
                    text: read.text(Some(written))?,
                    state: UseState::Found,
                    item: None,
                    file: Some(file.clone()),
                },
            })
        })
        .collect()
}
