//! Determines which skill runs when names conflict (see "Resolve skills that share a name" in
//! skills). Managed skills (called enterprise skills in the documentation) override user skills,
//! user skills override project skills, and skills override commands. Plugin skills include the
//! plugin name, so they don't conflict. A skill synced from claude.ai yields its short name to
//! another command with the same name but still runs under its full name.
//!
//! After reading all skills, `kind` in `skills/mod.rs` and the project page reader in
//! `skills/in_project.rs` call `settle`.
//!
//! Official documentation: <https://code.claude.com/docs/en/skills> ("Resolve skills that share a
//! name" and "When a synced skill name matches another command").

use crate::model::{Detail, Group, Item, Source};

/// The prefix of a synced skill's full name (see "When a synced skill name matches another command"
/// in skills).
const SYNCED_PREFIX: &str = "/anthropic-skills:";

/// Ranks items that compete by name. Lower numbers take precedence, in order from managed items to
/// user skills, user commands, project skills, and project commands. Plugin and synced skills don't
/// compete by this name and return `None`.
fn rank(item: &Item) -> Option<u8> {
    match (item.source, item.group) {
        (Source::Managed, _) => Some(0),
        (Source::User, Group::Commands) => Some(2),
        (Source::User, _) => Some(1),
        (Source::Project, Group::Commands) => Some(4),
        (Source::Project, _) => Some(3),
        _ => None,
    }
}

/// Marks each overridden skill with the highest-ranked item of the same name. Switches synced
/// skills that yield their short names to their full names.
pub(super) fn settle(items: &mut [Item]) {
    // The name, rank, and ID of each item that can have a name conflict.
    let ranked: Vec<(String, u8, String)> = items
        .iter()
        .filter(|item| !matches!(&item.detail, Detail::Skill(skill) if skill.blocked_by_policy || skill.diagnostic.is_some()))
        .filter_map(|i| Some((i.name.clone(), rank(i)?, i.id.clone())))
        .collect();
    // Plugin skills can also use their short names unless another command takes them (see skills).
    // Collect all short names except those of synced skills.
    let short_names: Vec<String> = items
        .iter()
        .filter(|i| i.source != Source::Synced)
        .filter(|item| !matches!(&item.detail, Detail::Skill(skill) if skill.blocked_by_policy || skill.diagnostic.is_some()))
        .map(|i| i.name.to_lowercase())
        .collect();
    for item in items.iter_mut() {
        let name = item.name.clone();
        let strength = rank(item);
        let source = item.source;
        let Detail::Skill(skill) = &mut item.detail else {
            continue;
        };
        if skill.diagnostic.is_some() {
            continue;
        }
        if let Some(mine) = strength {
            skill.replaced_by = ranked
                .iter()
                .filter(|(other, theirs, _)| *other == name && *theirs < mine)
                .min_by_key(|(_, theirs, _)| *theirs)
                .map(|(_, _, id)| id.clone());
        }
        // Compare synced skill names without regard to case (see skills). On a conflict, replace
        // the leading `/` with `/anthropic-skills:`.
        if source == Source::Synced
            && short_names.contains(&name.to_lowercase())
            && !skill.command.starts_with(SYNCED_PREFIX)
        {
            skill.command = skill.command.replacen('/', SYNCED_PREFIX, 1);
        }
    }
}
