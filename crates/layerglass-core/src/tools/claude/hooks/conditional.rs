//! Hooks defined in skill and subagent front matter. Reuses the handlers and source rows for hooks
//! in settings. These hooks register only when the component is used. Project sources require the
//! trust checks described in <https://code.claude.com/docs/en/hooks#hooks-in-skills-and-agents>.

use std::path::Path;

use super::Switches;
use crate::format::json::{Json, Step};
use crate::model::{Detail, HookContext, HookOff, Item, Kind, KindId, Source};
use crate::reading::Builder;
use crate::reading::hook_handlers::{HOOKS, Origin, PluginOrigin, Repeats, handlers};
use crate::tools::claude::{plugins::Registry, settings::Effective};

/// Evidence of project trust stored in the global configuration. The tool page doesn't need it when
/// no project is open.
pub(crate) struct ProjectTrust<'a> {
    /// The file ID for the global record. Project subagents require a separate trust record for the
    /// directory containing their definition.
    pub global: Option<&'a str>,
    /// Whether the current project is trusted. Project skills use the same trust scope as project
    /// settings.
    pub covered: bool,
}

/// Adds hooks defined here in front matter to `kind`. The skills and subagents already read are in
/// `components`. The `registry` supplies plugin paths.
pub(crate) fn append(
    kind: &mut Kind,
    components: [&Kind; 2],
    effective: &Effective,
    registry: &Registry,
    project: Option<ProjectTrust<'_>>,
    b: &mut Builder,
) {
    let switches = Switches::read(effective);
    for (kind_id, item) in components
        .into_iter()
        .flat_map(|kind| kind.items.iter().map(|item| (kind.id, item)))
    {
        let Some(opened) = b.open(&item.file) else {
            continue;
        };
        let Some(read) = opened.json() else { continue };
        let Some(events) = read.node.get(HOOKS) else {
            continue;
        };
        let plugin = registry
            .on()
            .find(|(plugin, _)| item.plugin.as_deref() == Some(plugin.item.as_str()));
        let origin = Origin {
            kind: KindId::Hooks,
            event: |_| crate::reading::hook_handlers::Event::Required,
            fields: super::fields,
            source: item.source,
            plugin: plugin.map(|(plugin, _)| PluginOrigin {
                id: &plugin.id,
                item: &plugin.item,
            }),
            variables: super::super::command_variables(
                b,
                plugin.map(|(p, root)| (root, p.data_dir(&b.config_dir))),
            ),
            exec: super::super::PATHS,
            description: None,
        };
        let reason = definition_off(item, project.as_ref(), read.key, b);
        let at = [Step::Name(HOOKS.to_owned())];
        let mut rows = handlers(
            b.roots(),
            &read,
            events,
            &at,
            &origin,
            &mut Repeats::new(),
            b,
        );
        for row in &mut rows {
            switches.mark(row, registry, b);
            if let Detail::Hook(hook) = &mut row.detail {
                hook.context = Some(HookContext {
                    item: item.id.clone(),
                    name: item.name.clone(),
                    kind: kind_id,
                });
                if hook.off != Some(HookOff::InvalidType) {
                    hook.off = if reason == Some(HookOff::UnknownProjectHookTrust) {
                        hook.off.or(reason)
                    } else {
                        reason.or(hook.off)
                    };
                }
                if kind_id == KindId::Subagents && item.plugin.is_none() && hook.event == "Stop" {
                    hook.event = "SubagentStop".to_owned();
                }
            }
        }
        kind.items.extend(rows);
    }
}

/// Whether the component's state or the project's trust status prevents this definition from
/// registering.
fn definition_off(
    item: &Item,
    project: Option<&ProjectTrust<'_>>,
    key: &str,
    b: &Builder,
) -> Option<HookOff> {
    if matches!(item.detail, Detail::Subagent(_)) && item.plugin.is_some() {
        return Some(HookOff::PluginAgentHooks);
    }
    if inactive(item) {
        return Some(HookOff::ComponentInactive);
    }
    let project = project.filter(|_| item.source == Source::Project)?;
    match &item.detail {
        Detail::Skill(_) if !project.covered => Some(HookOff::UnknownProjectHookTrust),
        Detail::Subagent(_) if !trusted_agent_folder(Path::new(key), project, b) => {
            Some(HookOff::NeedsAgentTrust)
        }
        _ => None,
    }
}

/// Reuses the component's status when its loading rules have already excluded this definition.
pub(super) fn inactive(item: &Item) -> bool {
    match &item.detail {
        Detail::Skill(skill) => {
            skill.diagnostic.is_some()
                || skill.blocked_by_policy
                || skill.replaced_by.is_some()
                || skill.visibility.as_deref() == Some("off")
        }
        Detail::Subagent(agent) => agent.skip.is_some(),
        _ => false,
    }
}

/// Locates the subagent's project directory via `.claude/agents` and reads that directory's own
/// trust record.
fn trusted_agent_folder(path: &Path, project: &ProjectTrust<'_>, b: &Builder) -> bool {
    let folder = path.ancestors().find_map(|path| {
        let parent = path.parent()?;
        (path.file_name()? == "agents" && parent.file_name()? == ".claude")
            .then(|| parent.parent())
            .flatten()
    });
    let (Some(folder), Some(global)) = (folder, project.global) else {
        return false;
    };
    b.loaded(global)
        .and_then(|loaded| loaded.node())
        .and_then(|node| node.get("projects"))
        .and_then(|projects| projects.get(&Builder::key(folder)))
        .and_then(|record| record.get("hasTrustDialogAccepted"))
        .is_some_and(|value| matches!(value.value, Json::Bool(true)))
}
