//! Managed restrictions on plugin customization. Shared rules have already selected the settings
//! sources. These rules determine load eligibility and field status by kind and item source. See
//! <https://code.claude.com/docs/en/settings-reference#strictpluginonlycustomization>.

use super::{Effective, Value};
use crate::model::{AgentSkip, Detail, FieldOff, Item, KindId, Source};

/// Checks whether the effective policy locks the given documented kind. Ignores unknown names.
fn locked(effective: &Effective, kind: KindId) -> bool {
    let name = match kind {
        KindId::Skills => "skills",
        KindId::Subagents => "agents",
        KindId::Hooks => "hooks",
        KindId::Mcp => "mcp",
        _ => return false,
    };
    effective
        .get(&["strictPluginOnlyCustomization"])
        .is_some_and(|policy| {
            policy.boolean() == Some(true)
                || policy.items.iter().any(|item| item.text() == Some(name))
        })
}

/// Skips Skills directory plugins entirely if any known kind is locked. Marketplace source lists
/// can also restrict these plugins independently.
pub(crate) fn directory_plugins_blocked(effective: &Effective) -> bool {
    [
        KindId::Skills,
        KindId::Subagents,
        KindId::Hooks,
        KindId::Mcp,
    ]
    .into_iter()
    .any(|kind| locked(effective, kind))
        || effective
            .get(&["strictKnownMarketplaces"])
            .is_some_and(|list| !skills_directory_source(list))
        || effective
            .get(&["blockedMarketplaces"])
            .is_some_and(skills_directory_source)
}

/// Checks whether the marketplace source list explicitly includes `skills-dir`. Source matching
/// follows the directory plugin restrictions in plugins/loading.
fn skills_directory_source(list: &Value) -> bool {
    list.items
        .iter()
        .any(|item| item.get("source").and_then(Value::text) == Some("skills-dir"))
}

/// Checks whether the lock on the given kind affects this source. Managed sources and marketplace
/// plugins remain available. Directory plugins follow the conditions for loading the plugin as a
/// whole.
pub(crate) fn blocked(
    effective: &Effective,
    source: Source,
    kind: KindId,
    directory_plugin: bool,
) -> bool {
    if directory_plugin {
        return directory_plugins_blocked(effective);
    }
    !matches!(source, Source::Managed | Source::Plugin) && locked(effective, kind)
}

/// Returns the ordinary sources disabled by policy for this kind so the list of sources read stays
/// consistent with item status.
pub(crate) fn blocked_sources(effective: &Effective, kind: KindId) -> Vec<Source> {
    [Source::User, Source::Project, Source::Synced]
        .into_iter()
        .filter(|source| blocked(effective, *source, kind, false))
        .collect()
}

/// Marks how policy affects the skills and subagents already read, preserving original fields and
/// sources. Hook handlers use their own switches to evaluate the same policy.
pub(crate) fn mark(items: &mut [Item], effective: &Effective) {
    for item in items {
        let hooks_blocked = blocked(effective, item.source, KindId::Hooks, false);
        match &mut item.detail {
            Detail::Skill(skill) => {
                skill.blocked_by_policy = blocked(effective, item.source, KindId::Skills, false);
                let declares_hooks = skill.fields.iter().any(|field| field.name == "hooks");
                let fork = skill
                    .fields
                    .iter()
                    .any(|field| field.name == "context" && field.value.text == "fork");
                if hooks_blocked && declares_hooks {
                    for field in &mut skill.fields {
                        if field.name == "hooks" || (field.name == "allowed-tools" && !fork) {
                            field.ignored = Some(FieldOff::PluginOnly);
                        }
                    }
                }
            }
            Detail::Subagent(agent) => {
                if blocked(effective, item.source, KindId::Subagents, false) {
                    agent.skip.get_or_insert(AgentSkip::PluginOnly);
                }
                if hooks_blocked {
                    for field in &mut agent.fields {
                        if field.name == "hooks" {
                            field.ignored = Some(FieldOff::PluginOnly);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}
