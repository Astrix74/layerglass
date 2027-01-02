//! Managed files must load together. Errors in trusted files prevent startup. Kimi skips files with
//! unsafe permissions.
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/app/managedPolicy/managedPolicyService.ts#L258-L438>
use super::super::{configs::Configs, plugins::Plugins};
use crate::model::declaration::{Category, Reason, Scope, State};
use crate::sources::Discovery;

/// Preserves errors, switches, overrides and read limits. Points everything else that would have
/// loaded to the file with the error.
pub(in super::super) fn conclude(scan: &mut Discovery<'_>, configs: &Configs, plugins: &Plugins) {
    let bad = scan
        .catalog
        .files
        .iter()
        .enumerate()
        .find_map(|(file, row)| {
            if row.scope != Scope::Managed {
                return None;
            }
            let wrong = row.facts.iter().any(|fact| {
                fact.state == State::Invalid && fact.reason != Reason::MissingConnection
            });
            let rejects = match row.kind {
                Category::Settings => configs.rejects(file),
                Category::Mcp | Category::Permissions | Category::Plugins => true,
                _ => false,
            };
            (wrong && rejects).then_some(file)
        });
    let Some(file) = bad.or_else(|| oversize(scan, plugins)) else {
        missing_policy(scan);
        return;
    };
    for row in &mut scan.catalog.files {
        for fact in &mut row.facts {
            if fact.state == State::Selected
                || fact.reason == Reason::InvalidSibling
                    && fact.related.is_none()
                    && row.scope == Scope::Managed
                || fact.state == State::Unconfirmed
                    && matches!(
                        fact.reason,
                        Reason::EntryPointRequired
                            | Reason::RuntimeRequired
                            | Reason::TrustRequired
                    )
            {
                fact.set(State::Disabled, Reason::InvalidSibling, Some(file));
            }
        }
    }
}

/// Combined instructions can't exceed 64 KiB, including headings, filenames and blank lines between
/// sections.
/// <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/app/managedPolicy/managedPolicyService.ts#L412-L438>
fn oversize(scan: &mut Discovery<'_>, plugins: &Plugins) -> Option<usize> {
    let mut total = "# Organization-Managed Policy Instructions".len();
    let root = scan.roots.system_path(super::ROOT);
    for file in 0..scan.catalog.files.len() {
        let row = &scan.catalog.files[file];
        if row.scope != Scope::Managed
            || row.kind != Category::Instructions
            || row.facts.iter().any(|f| f.state != State::Selected)
        {
            continue;
        }
        let Some(len) = length(scan, file) else {
            continue;
        };
        let label = scan.catalog.paths[file]
            .strip_prefix(&root)
            .ok()?
            .to_string_lossy();
        total += 7 + label.len() + len;
        if total > 64 * 1024 {
            return Some(invalid(scan, file));
        }
    }
    let mut active: Vec<_> = plugins
        .list
        .iter()
        .enumerate()
        .filter(|(_, p)| p.managed && p.closed.is_none())
        .collect();
    active.sort_by_key(|(_, p)| &p.id);
    for (i, plugin) in active {
        let inline = plugin
            .manifest
            .as_ref()
            .and_then(|doc| doc.data["systemPrompt"].as_str())
            .map_or(0, |s| s.trim().len());
        let external = plugins
            .prompts
            .iter()
            .find(|(n, _)| *n == i)
            .and_then(|(_, file)| length(scan, *file))
            .unwrap_or(0);
        if inline + external == 0 {
            continue;
        }
        let join = if inline > 0 && external > 0 { 2 } else { 0 };
        total += 7 + "plugins/".len() + plugin.id.len() + inline + join + external;
        if total > 64 * 1024 {
            return Some(invalid(scan, plugin.file));
        }
    }
    None
}

/// Strips a leading BOM and trims whitespace from both ends of each instruction file. Skips empty
/// content when joining files.
fn length(scan: &mut Discovery<'_>, file: usize) -> Option<usize> {
    let text = scan.source(file)?.trim_start_matches('\u{feff}').trim();
    (!text.is_empty()).then_some(text.len())
}

/// Identifies the instruction file or plugin that pushes the total length over the limit.
fn invalid(scan: &mut Discovery<'_>, file: usize) -> usize {
    if let Some(fact) = scan.catalog.files[file].facts.first_mut() {
        fact.set(State::Invalid, Reason::TooLarge, None);
    }
    file
}

/// When the policy is unreadable, marks only models, permissions, hooks, plugins and servers as
/// uncertain.
fn missing_policy(scan: &mut Discovery<'_>) {
    let Some(file) = scan.catalog.files.iter().position(|row| {
        row.scope == Scope::Managed
            && row.kind == Category::Permissions
            && row
                .facts
                .iter()
                .any(|fact| fact.state == State::Unconfirmed)
    }) else {
        return;
    };
    for row in &mut scan.catalog.files {
        for fact in &mut row.facts {
            let restricted = match fact.kind {
                Category::Mcp | Category::Hooks | Category::Plugins => true,
                Category::Models => fact.key == "default_model" || fact.key.starts_with("models."),
                Category::Permissions => {
                    fact.key == "default_permission_mode"
                        || row.scope != Scope::Managed
                            && matches!(fact.key.as_str(), "permission.allow" | "permission.rules")
                }
                _ => false,
            };
            if restricted && fact.state == State::Selected {
                fact.set(State::Unconfirmed, Reason::IncompleteSource, Some(file));
            }
        }
    }
}
