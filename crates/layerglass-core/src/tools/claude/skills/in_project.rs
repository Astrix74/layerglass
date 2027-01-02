//! Skills and commands added by a project and changes the project makes to this setup's skills.
//!
//! The project reader in `project/kinds.rs` calls `in_project`, re-exported by `skills/mod.rs`.
//!
//! Official documentation: <https://code.claude.com/docs/en/skills> ("Load skills in monorepos and
//! subdirectories", "Resolve skills that share a name", and "Override skill visibility from
//! settings").

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::{Origin, Reader, account, precedence};
use crate::fs::paths::{self, Roots};
use crate::model::{Detail, Item, Kind, KindId, Source};
use crate::reading::Builder;
use crate::sources::repo;
use crate::tools::claude::plugins::Registry;
use crate::tools::claude::settings::Effective;

/// Returns two sets of items for Skills on the project page. The first contains the project's own
/// skills and commands plus those from plugins enabled only in this project (`here`). The second
/// contains skills from `setup` that differ in this project because of project-level
/// `skillOverrides`, name conflicts with project skills, or policy restrictions on skills or their
/// fields. `dir` is the project directory, and `effective` holds the project settings merged
/// according to source and trust rules.
pub(crate) fn in_project(
    roots: &Roots,
    dir: &Path,
    effective: &Effective,
    setup: &Kind,
    here: &Registry,
    b: &mut Builder,
) -> (Kind, Vec<Item>) {
    let overrides = account::overrides(effective, b);
    let mut r = Reader {
        roots,
        b,
        overrides,
        blocked_sources: crate::tools::claude::settings::rules::customization::blocked_sources(
            effective,
            KindId::Skills,
        ),
        seen: HashSet::new(),
        items: Vec::new(),
    };
    let own = Origin::own(Source::Project);
    for folder in skill_folders_of(roots, dir) {
        r.skills_in(&folder.join(".claude/skills"), &own, &here.skill_folders);
        r.commands_in(&folder.join(".claude/commands"), &own);
    }
    for (plugin, root) in here.on() {
        r.plugin_skills(plugin, root);
        r.plugin_commands(plugin, root);
    }
    // Destructure the `Reader` after reading to get the items and `skillOverrides`.
    let Reader {
        mut items,
        overrides,
        ..
    } = r;
    // Reapply the project's `skillOverrides` to the setup's skills. Plugin skills are unaffected.
    let mut all = setup.items.clone();
    for item in &mut all {
        if item.plugin.is_none()
            && let Detail::Skill(skill) = &mut item.detail
        {
            let (visibility, uses) = overrides
                .get(&item.name)
                .map(|(value, uses)| (Some(value.clone()), uses.clone()))
                .unwrap_or_default();
            skill.visibility = visibility;
            skill.uses = uses;
        }
    }
    // Put the setup's skills first and the project's additions last, then resolve name conflicts
    // across both sets. `split_off` separates the project's additions again, leaving the setup's
    // skills in `all`.
    let first_own = all.len();
    all.append(&mut items);
    crate::tools::claude::settings::rules::customization::mark(&mut all, effective);
    precedence::settle(&mut all);
    let items = all.split_off(first_own);
    // Use `zip` to pair each item with its counterpart on the tool page. Keep only those that
    // differ.
    let restated = setup
        .items
        .iter()
        .zip(all)
        .filter(|(before, after)| reads_differently(before, after))
        .map(|(_, after)| after)
        .collect();
    let kind = Kind {
        id: KindId::Skills,
        files: Vec::new(),
        items,
        unread: Vec::new(),
    };
    (kind, restated)
}

/// Looks for project skill directories from the project directory `dir` up to the repository root.
/// If the worktree root has no `.claude/skills` of its own, also includes the main checkout's
/// directory (see "Load skills in monorepos and subdirectories" in skills).
fn skill_folders_of(roots: &Roots, dir: &Path) -> Vec<PathBuf> {
    let mut folders = repo::folders_up(roots, dir);
    if let Some(repo) = repo::of(roots, dir)
        && repo.main != repo.root
        && paths::real_dir(&repo.root.join(".claude/skills")).is_none()
    {
        folders.push(repo.main);
    }
    folders
}

/// Compares visibility, switch sources, the overriding item, the command to type, policy blocks,
/// and which fields the policy ignores.
fn reads_differently(before: &Item, after: &Item) -> bool {
    match (&before.detail, &after.detail) {
        (Detail::Skill(a), Detail::Skill(b)) => {
            a.visibility != b.visibility
                || a.uses != b.uses
                || a.replaced_by != b.replaced_by
                || a.command != b.command
                || a.blocked_by_policy != b.blocked_by_policy
                || a.fields
                    .iter()
                    .zip(&b.fields)
                    .any(|(a, b)| a.ignored != b.ignored)
        }
        _ => false,
    }
}
