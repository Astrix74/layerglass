//! Builds diagnostics from parsed items using the enablement, trust, and override decisions for the
//! current configuration scope.

use std::collections::{HashMap, HashSet};

use crate::model::ids;
use crate::model::{
    AgentSkip, ConfigIgnored, ConfigurationDiagnostic, Detail, DiagnosticReason, DiagnosticSource,
    DiagnosticState, HookOff, Item, Kind, KindId, McpOff, MergedKey, PluginState, ProjectSettings,
    ReferenceProblem, Scope, SettingExclusion, SettingTrust, SetupFile, Written,
};

/// Indexes the current scope before collecting diagnostics. A setting also shown on the messaging
/// page keeps its diagnostic under settings.
pub(super) fn diagnostics(
    kinds: &[Kind],
    scope: &[SetupFile],
    settings: Option<&ProjectSettings>,
    files: &HashMap<&str, &crate::model::FileMeta>,
) -> Vec<ConfigurationDiagnostic> {
    let items: HashMap<_, _> = kinds
        .iter()
        .flat_map(|kind| kind.items.iter().map(|item| (item.id.as_str(), item)))
        .collect();
    let idle: HashSet<_> = scope
        .iter()
        .filter(|file| file.idle)
        .map(|file| file.file.as_str())
        .collect();
    let excluded: HashMap<_, _> = settings
        .into_iter()
        .flat_map(|settings| &settings.not_counted)
        .map(|setting| (setting.item.as_str(), &setting.reason))
        .collect();
    let mut out = Vec::new();
    let effective_references = settings.map(EffectiveReferences::new);
    for kind in kinds.iter().filter(|kind| kind.id != KindId::Messaging) {
        if kind.id == KindId::CodeIntelligence {
            language_conflicts(kind, &idle, &mut out);
        }
        for item in &kind.items {
            let state = availability(item, &idle);
            // File diagnostics cover entry points that can't be opened. Trust, run mode, and
            // missing dependencies only explain whether the item takes effect.
            if let Detail::Declaration(fact) = &item.detail
                && fact.state == crate::model::declaration::State::Invalid
                && !files.get(item.file.as_str()).is_some_and(|file| {
                    file.error.is_some()
                        || matches!(
                            file.state,
                            crate::model::FileState::InvalidPlist
                                | crate::model::FileState::Unreadable
                        )
                })
            {
                let mut issue = record(
                    kind.id,
                    item,
                    &ids::id('d', &[&item.id, fact.reason.key()]),
                    DiagnosticState::Problem,
                    DiagnosticReason::InvalidSetting,
                    None,
                );
                issue
                    .related
                    .extend(fact.relations.iter().map(|relation| DiagnosticSource {
                        file: relation.file.clone(),
                        lines: None,
                        item: relation.item.clone(),
                    }));
                out.push(issue);
            }
            let definition = match &item.detail {
                Detail::Skill(skill) => skill.diagnostic.as_ref(),
                Detail::Hook(hook) => hook.diagnostic.as_ref(),
                Detail::McpServer(server) => server.diagnostic.as_ref(),
                Detail::Subagent(agent) => agent.diagnostic.as_ref(),
                _ => None,
            };
            if let Some(issue) = definition {
                let state = match issue.reason {
                    // Disabling this item can't help when the entire configuration is unreadable.
                    _ if issue.blocks_configuration => DiagnosticState::Problem,
                    DiagnosticReason::UnknownType => DiagnosticState::Unknown,
                    DiagnosticReason::SkippedHook => DiagnosticState::Inactive,
                    _ => state,
                };
                let mut result = record(
                    kind.id,
                    item,
                    &issue.key,
                    state,
                    issue.reason.clone(),
                    issue.written.as_ref(),
                );
                result.related = issue.related.iter().map(written_source).collect();
                result.blocks_configuration = issue.blocks_configuration;
                out.push(result);
            }
            for (position, reference) in item.uses().iter().enumerate() {
                let Some(problem) = reference.problem else {
                    continue;
                };
                let state = match problem {
                    ReferenceProblem::Unavailable | ReferenceProblem::Network => {
                        DiagnosticState::Unknown
                    }
                    _ if matches!(item.detail, Detail::Setting(_) | Detail::ConfigKey(_)) => {
                        effective_references.as_ref().map_or(state, |current| {
                            current.state(item, reference.written.as_ref(), state)
                        })
                    }
                    _ if definition.is_some_and(|problem| {
                        problem.reason == DiagnosticReason::TransportConflict
                    }) =>
                    {
                        DiagnosticState::Inactive
                    }
                    _ => state,
                };
                let key = match &item.detail {
                    Detail::Hook(hook) => hook.definition.as_str(),
                    _ => item.id.as_str(),
                };
                let mut result = record(
                    kind.id,
                    item,
                    &ids::id('d', &[key, "reference", &position.to_string()]),
                    state,
                    DiagnosticReason::Reference { problem },
                    reference.written.as_ref(),
                );
                result.target = Some(reference.text.clone()).filter(|text| !text.is_empty());
                out.push(result);
            }
            if let Some(reason) = setting_reason(item, excluded.get(item.id.as_str()).copied()) {
                let written = match &item.detail {
                    Detail::Setting(setting) => setting.value.written.as_ref(),
                    Detail::ConfigKey(key) => key.value.written.as_ref(),
                    _ => None,
                };
                out.push(record(
                    kind.id,
                    item,
                    &ids::id('d', &[&item.id, "setting"]),
                    state,
                    reason,
                    written,
                ));
            }
            if let Some(diagnostic) = plugin_problem(kind.id, item, &items) {
                out.push(diagnostic);
            }
        }
    }
    out
}

/// The original values in effect and the source of each leaf. A merged container can draw from
/// several files. Overriding one value doesn't disable other leaves.
pub(in crate::rules) struct EffectiveReferences<'a> {
    /// Looks up effective values by settings key and retains the leaf where the command is actually
    /// written.
    keys: HashMap<&'a str, &'a MergedKey>,
    /// A damaged source affects the candidate values, so whether the command loads is unknown.
    unresolved: bool,
}

impl<'a> EffectiveReferences<'a> {
    /// Reuses each leaf's location from the merge result.
    pub(in crate::rules) fn new(settings: &'a ProjectSettings) -> Self {
        Self {
            keys: settings
                .merged
                .iter()
                .map(|key| (key.key.as_str(), key))
                .collect(),
            unresolved: !settings.unresolved.is_empty(),
        }
    }

    /// Keeps overridden references visible at their original locations. If an active source file is
    /// damaged, the effect of the reference remains unconfirmed.
    fn state(
        &self,
        item: &Item,
        written: Option<&Written>,
        current: DiagnosticState,
    ) -> DiagnosticState {
        if current != DiagnosticState::Problem {
            return current;
        }
        match self.applies(item, written) {
            Some(true) => current,
            Some(false) => DiagnosticState::Inactive,
            None => DiagnosticState::Unknown,
        }
    }

    /// Checks whether the command comes from an effective leaf. If a damaged source could change
    /// which value takes precedence, leaves the result unknown so Health, Sharing, and the file
    /// list can each display it.
    pub(in crate::rules) fn applies(&self, item: &Item, written: Option<&Written>) -> Option<bool> {
        let file = written.map_or(item.file.as_str(), |position| position.file.as_str());
        let active = self.keys.get(item.name.as_str()).is_some_and(|key| {
            let source = key.value.as_ref().and_then(|value| match &item.detail {
                // Objects such as `statusLine` merge field by field. An old `command` no longer
                // counts even if other fields still come from the original file.
                Detail::Setting(_) => value
                    .entries
                    .iter()
                    .find(|field| field.depth == 0 && field.name.as_deref() == Some("command"))
                    .and_then(|field| field.written.as_ref()),
                _ => value.written.as_ref(),
            });
            source.map_or(key.winner == item.id, |source| source.file == file)
        });
        if active && self.unresolved {
            None
        } else {
            Some(active)
        }
    }
}

/// Determines whether switches, precedence, or trust conditions currently keep a known issue from
/// having any effect.
fn availability(item: &Item, idle: &HashSet<&str>) -> DiagnosticState {
    use DiagnosticState::{Inactive, Problem, Unknown};
    if idle.contains(item.file.as_str()) {
        return Inactive;
    }
    match &item.detail {
        Detail::Declaration(d)
            if !matches!(
                d.state,
                crate::model::declaration::State::Selected
                    | crate::model::declaration::State::Unconfirmed
            ) =>
        {
            Inactive
        }
        Detail::Memory(memory) if memory.off.is_some() => Inactive,
        Detail::Skill(skill) if !skill.selected() => Inactive,
        Detail::Subagent(agent)
            if matches!(
                agent.skip,
                Some(AgentSkip::Overridden | AgentSkip::PluginOnly)
            ) =>
        {
            Inactive
        }
        Detail::Setting(setting) if setting.trust == SettingTrust::Required => Inactive,
        Detail::Setting(setting) if matches!(setting.trust, SettingTrust::Unknown { .. }) => {
            Unknown
        }
        Detail::ConfigKey(key)
            if key
                .ignored
                .is_some_and(|why| why != ConfigIgnored::NotInProject) =>
        {
            Inactive
        }
        Detail::Hook(hook) => match hook.off {
            None | Some(HookOff::InvalidType) => Problem,
            Some(
                HookOff::UnknownConfig
                | HookOff::UnknownRequirements
                | HookOff::UnknownPluginOrder
                | HookOff::UnknownHttpUrl
                | HookOff::UnknownProjectHookTrust,
            ) => Unknown,
            Some(_) => Inactive,
        },
        Detail::McpServer(server) => match server.off {
            None | Some(McpOff::UrlWithoutType | McpOff::InvalidManaged) => Problem,
            Some(
                McpOff::UnknownConfig
                | McpOff::UnknownRequirements
                | McpOff::UnknownPolicy
                | McpOff::NeedsConfirmation
                | McpOff::UnknownLocalTrust,
            ) => Unknown,
            Some(_) => Inactive,
        },
        _ => Problem,
    }
}

/// Considers only explicit placement restrictions, administrator deny rules, and known enum values.
fn setting_reason(item: &Item, excluded: Option<&SettingExclusion>) -> Option<DiagnosticReason> {
    match (&item.detail, excluded) {
        (Detail::Setting(setting), _) if !setting.only_in.is_empty() => {
            Some(DiagnosticReason::SettingLocation {
                allowed: setting.only_in.clone(),
            })
        }
        (Detail::ConfigKey(key), _) if key.ignored == Some(ConfigIgnored::NotInProject) => {
            Some(DiagnosticReason::SettingLocation {
                allowed: vec![Scope::User],
            })
        }
        (
            _,
            Some(
                SettingExclusion::ManagedBoolean
                | SettingExclusion::ManagedValue
                | SettingExclusion::InvalidRestriction,
            ),
        ) => Some(DiagnosticReason::InvalidSetting),
        (Detail::Setting(setting), _) if !setting.valid => Some(DiagnosticReason::InvalidSetting),
        (Detail::McpServer(server), _) if server.off == Some(McpOff::InvalidManaged) => {
            Some(DiagnosticReason::InvalidSetting)
        }
        _ => None,
    }
}

/// For a missing plugin, points to the original switch that enables it. For a manifest conflict,
/// points to the manifest. Keeps the status unknown until installation is verified.
fn plugin_problem(
    kind: KindId,
    item: &Item,
    items: &HashMap<&str, &Item>,
) -> Option<ConfigurationDiagnostic> {
    let Detail::Plugin(plugin) = &item.detail else {
        return None;
    };
    let (reason, state) = match plugin.state {
        PluginState::Conflict => (DiagnosticReason::PluginConflict, DiagnosticState::Problem),
        PluginState::Missing => (DiagnosticReason::PluginMissing, DiagnosticState::Problem),
        PluginState::InstallationUnknown => (
            DiagnosticReason::PluginUnavailable,
            DiagnosticState::Unknown,
        ),
        _ => return None,
    };
    let written = if matches!(
        plugin.state,
        PluginState::Missing | PluginState::InstallationUnknown
    ) {
        let switch = plugin.switches.first()?;
        switch.written.clone().or_else(|| {
            let row = items.get(switch.item.as_deref()?)?;
            Some(Written {
                file: row.file.clone(),
                lines: row.lines?,
            })
        })
    } else {
        None
    };
    Some(record(
        kind,
        item,
        &ids::id('d', &[&item.id, "plugin"]),
        state,
        reason,
        written.as_ref(),
    ))
}

/// Uses the original value if its exact range is known. Otherwise opens the item or file containing
/// the definition.
fn record(
    kind: KindId,
    item: &Item,
    key: &str,
    state: DiagnosticState,
    reason: DiagnosticReason,
    written: Option<&Written>,
) -> ConfigurationDiagnostic {
    let mut source = written.map_or_else(
        || DiagnosticSource {
            file: item.file.clone(),
            lines: item.lines,
            item: None,
        },
        written_source,
    );
    source.item = Some(item.id.clone());
    ConfigurationDiagnostic {
        id: key.to_owned(),
        kind,
        state,
        reason,
        target: None,
        source,
        related: Vec::new(),
        aliases: Vec::new(),
        affected: Vec::new(),
        blocks_configuration: false,
    }
}

/// Converts the location to one that uses only IDs from the report.
fn written_source(written: &Written) -> DiagnosticSource {
    DiagnosticSource {
        file: written.file.clone(),
        lines: Some(written.lines),
        item: None,
    }
}

/// Claude Code uses only the first language server registered for each file extension. Files alone
/// can't establish registration order. Reports conflicts by extension, retaining all participants
/// and valid mappings for other extensions.
/// <https://code.claude.com/docs/en/plugins/code-intelligence>
fn language_conflicts(kind: &Kind, idle: &HashSet<&str>, out: &mut Vec<ConfigurationDiagnostic>) {
    let mut claims = std::collections::BTreeMap::<&str, Vec<&Item>>::new();
    for item in &kind.items {
        let Detail::LanguageServer(server) = &item.detail else {
            continue;
        };
        if idle.contains(item.file.as_str()) {
            continue;
        }
        for language in &server.languages {
            let servers = claims.entry(&language.extension).or_default();
            if servers.last().is_none_or(|last| last.id != item.id) {
                servers.push(item);
            }
        }
    }
    for (extension, servers) in claims {
        let [first, others @ ..] = servers.as_slice() else {
            continue;
        };
        if others.is_empty() {
            continue;
        }
        let mut issue = record(
            kind.id,
            first,
            &ids::id('d', &[&first.id, "language", extension]),
            DiagnosticState::Problem,
            DiagnosticReason::LanguageConflict {
                extension: extension.into(),
            },
            None,
        );
        issue.related = others
            .iter()
            .map(|item| DiagnosticSource {
                file: item.file.clone(),
                item: Some(item.id.clone()),
                lines: item.lines,
            })
            .collect();
        out.push(issue);
    }
}
