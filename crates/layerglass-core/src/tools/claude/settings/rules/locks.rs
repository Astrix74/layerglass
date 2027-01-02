//! Settings keys that can tighten restrictions. Each table defines where the rule applies so an
//! ordinary false value or empty list doesn't count as a policy lock. See the cross-source rules in
//! managed-settings and the managed precedence exceptions in settings.

use super::{Rejections, Value, managed, managed_only, models, repository};

/// Locks enabled in merge mode when any managed source sets them to true.
const TRUE_LOCKS: &[&[&str]] = &[
    &["allowManagedHooksOnly"],
    &["allowManagedPermissionRulesOnly"],
    &["allowManagedMcpServersOnly"],
    &["enforceAvailableModels"],
    &["disableAllHooks"],
    &["disableClaudeAiConnectors"],
    &["disableDirectMcpSkills"],
    &["disableRemoteControl"],
    &["disableSkillShellExecution"],
    &["disableSideloadFlags"],
    &["disableCommandPluginSources"],
    &["disableWorkflows"],
    &["disableWindowsBashCommandSplit"],
    &["disableAgentView"],
    &["disableArtifact"],
    &["disableBundledSkills"],
    &["fastModePerSessionOptIn"],
    &["isolatePeerMachines"],
    &["strictPluginOnlyCustomization"],
    &["permissions", "blockReadsOutsideWorkingDirectories"],
    &["permissions", "blockWritesOutsideWorkingDirectories"],
    &["permissions", "denyInsteadOfPrompting"],
    &["autoMode", "classifyAllShell"],
    &["sandbox", "enabled"],
    &["sandbox", "failIfUnavailable"],
    &["sandbox", "network", "allowManagedDomainsOnly"],
    &["sandbox", "network", "strictAllowlist"],
    &["sandbox", "filesystem", "allowManagedReadPathsOnly"],
    &["sandbox", "allowManagedExcludedCommandsOnly"],
    &["isolation", "required"],
];
/// Capabilities disabled when any managed source sets them to false.
const FALSE_LOCKS: &[&[&str]] = &[
    &["channelsEnabled"],
    &["skipDangerousModePermissionPrompt"],
    &["skipAutoPermissionPrompt"],
    &["enableArtifact"],
    &["enableWorkflows"],
    &["syncClaudeAiSkills"],
    &["syncClaudeAiPlugins"],
    &["useAutoModeDuringPlan"],
    &["enableAllProjectMcpServers"],
    &["skipWebFetchPreflight"],
    &["skipWorkflowUsageWarning"],
    &["autoUploadSessions"],
    &["remoteControlAtStartup"],
    &["remoteTools", "allowUnattendedServing"],
    &["autoContinueAtUsageLimit"],
    &["responseComparisonEnabled"],
    &["attribution", "sessionUrl"],
    &["sandbox", "autoAllowBashIfSandboxed"],
    &["sandbox", "allowUnsandboxedCommands"],
    &["sandbox", "enableWeakerNestedSandbox"],
    &["sandbox", "enableWeakerNetworkIsolation"],
    &["sandbox", "allowAppleEvents"],
    &["sandbox", "allowNestedUserNamespaces"],
    &["sandbox", "allowNewRepositories"],
    &["sandbox", "network", "allowAllUnixSockets"],
    &["sandbox", "network", "allowLocalBinding"],
    &["sandbox", "filesystem", "disabled"],
    &["sandbox", "credentials", "allowPlaintextInject"],
    &["isolation", "persistHome"],
];
/// Restrictive enum values, from most to least restrictive. Only the highest-priority policy source
/// can supply other values.
const ENUM_LOCKS: &[(&[&str], &[&str])] = &[
    (&["disableAutoMode"], &["disable"]),
    (&["disableDeepLinkRegistration"], &["disable"]),
    (
        &["permissions", "disableBypassPermissionsMode"],
        &["disable"],
    ),
    (&["permissions", "disableAutoMode"], &["disable"]),
    (&["worktree", "bgIsolation"], &["worktree"]),
    (&["crossSessionInbound"], &["refuse", "hold"]),
    (&["remoteControl", "shareHostProfile"], &["off", "basic"]),
    (&["modelProposedGoals"], &["disabled", "alwaysAsk"]),
    (&["feedbackDrafts"], &["off"]),
    (&["availableModelsMatch"], &["exact"]),
    (&["askUserQuestionTimeout"], &["never"]),
    (&["dialogExpiry"], &["never"]),
    (&["sandbox", "credentials", "sigv4", "streaming"], &["deny"]),
    (&["sandbox", "credentials", "sigv4", "presigned"], &["deny"]),
    (&["sandbox", "credentials", "sigv4", "sigv4a"], &["deny"]),
];
/// Behaviors any source can disable.
const EVERY_FALSE: &[&[&str]] = &[
    &["enableArtifact"],
    &["useAutoModeDuringPlan"],
    &["syncClaudeAiSkills"],
    &["syncClaudeAiPlugins"],
];

/// Keys that user, project, and local settings can restrict even when managed settings specify the
/// opposite. For keys allowed only in certain files, `scope` first removes sources that have no
/// effect. See
/// <https://code.claude.com/docs/en/settings#exceptions-to-managed-settings-precedence>.
const EVERY_SCOPE_TRUE: &[&[&str]] = &[
    &["autoMode", "classifyAllShell"],
    &["disableArtifact"],
    &["disableClaudeAiConnectors"],
    &["disableRemoteControl"],
    &["isolatePeerMachines"],
    &["permissions", "blockReadsOutsideWorkingDirectories"],
    &["permissions", "blockWritesOutsideWorkingDirectories"],
    &["permissions", "denyInsteadOfPrompting"],
];
/// Returns the stricter value for this boolean setting. Both correction of invalid managed values
/// and source merging use it. The stricter value for `forceRemoteSettingsRefresh` applies across
/// all managed sources. Other keys follow the tables above.
pub(super) fn strict_boolean(path: &[&str]) -> Option<bool> {
    if TRUE_LOCKS.contains(&path) || path == ["forceRemoteSettingsRefresh"] {
        Some(true)
    } else if FALSE_LOCKS.contains(&path) {
        Some(false)
    } else {
        None
    }
}

/// Also applies the restrictive values of boolean and enum locks when all managed sources
/// participate in the merge.
pub(super) fn managed<'a>(result: &mut Value<'a>, sources: &[Value<'a>], highest: &Value<'a>) {
    for (paths, strict) in [(TRUE_LOCKS, true), (FALSE_LOCKS, false)] {
        for path in paths {
            managed::from(result, path, highest);
            choose_bool(result, sources, path, strict);
        }
    }
    for (path, ordered) in ENUM_LOCKS {
        managed::from(result, path, highest);
        for strict in ordered.iter().rev() {
            choose_text(result, sources, path, strict);
        }
    }
    if result
        .get("strictPluginOnlyCustomization")
        .and_then(Value::boolean)
        != Some(true)
    {
        managed::combine_at(result, sources, &["strictPluginOnlyCustomization"]);
    }
}

/// Checks restrictive keys and the allow lists tied to locks regardless of which managed source is
/// selected.
pub(super) fn cross_source<'a>(result: &mut Value<'a>, sources: &[Value<'a>]) {
    for path in [
        &["allowManagedMcpServersOnly"][..],
        &["disableClaudeAiConnectors"],
        &["disableDirectMcpSkills"],
        &["forceRemoteSettingsRefresh"],
        &["sandbox", "network", "allowManagedDomainsOnly"],
        &["sandbox", "filesystem", "allowManagedReadPathsOnly"],
    ] {
        choose_bool(result, sources, path, true);
    }
    for path in EVERY_FALSE {
        choose_bool(result, sources, path, false);
    }
    choose_bool(
        result,
        sources,
        &["sandbox", "filesystem", "disabled"],
        false,
    );
    choose_bool(
        result,
        sources,
        &["sandbox", "network", "strictAllowlist"],
        true,
    );
    cap(result, sources);
    attribution(result, sources);
    for (lock, list) in [
        (
            &["allowManagedMcpServersOnly"][..],
            &["allowedMcpServers"][..],
        ),
        (
            &["sandbox", "network", "allowManagedDomainsOnly"][..],
            &["sandbox", "network", "allowedDomains"][..],
        ),
        (
            &["sandbox", "filesystem", "allowManagedReadPathsOnly"][..],
            &["sandbox", "filesystem", "allowRead"][..],
        ),
    ] {
        if result.at_path(lock).and_then(Value::boolean) == Some(true) {
            managed::combine_at(result, sources, list);
        }
    }
}

/// User and project settings can still disable these behaviors, lower the effort cap, or remove
/// commit attribution.
pub(super) fn across_scopes<'a>(
    result: &mut Value<'a>,
    layers: &[Value<'a>],
    rejected: &mut Rejections<'a>,
) {
    for path in EVERY_SCOPE_TRUE {
        choose_bool(result, layers, path, true);
    }
    for path in EVERY_FALSE {
        choose_bool(result, layers, path, false);
    }
    repository::personal_first(result, layers);
    repository::tighten(result, layers);
    cap(result, layers);
    attribution(result, layers);
    managed_only::apply(result, layers, rejected);
}

/// Selects the source that sets the stricter boolean value. Other values follow normal precedence.
fn choose_bool<'a>(result: &mut Value<'a>, sources: &[Value<'a>], path: &[&str], strict: bool) {
    if let Some(source) = sources
        .iter()
        .find(|source| source.at_path(path).and_then(Value::boolean) == Some(strict))
    {
        managed::from(result, path, source);
    }
}

/// Selects a source by the restrictive enum value. The node that specifies the enum still supplies
/// the result.
fn choose_text<'a>(result: &mut Value<'a>, sources: &[Value<'a>], path: &[&str], strict: &str) {
    if let Some(source) = sources
        .iter()
        .find(|source| source.at_path(path).and_then(Value::text) == Some(strict))
    {
        managed::from(result, path, source);
    }
}

/// Uses the lowest top-level effort cap.
fn cap<'a>(result: &mut Value<'a>, sources: &[Value<'a>]) {
    if let Some((_, source)) = sources
        .iter()
        .filter_map(|source| {
            models::effort(source.get("maxEffortLevel")?.text()?).map(|rank| (rank, source))
        })
        .min_by_key(|(rank, _)| *rank)
    {
        managed::from(result, &["maxEffortLevel"], source);
    }
}

/// Honors any source's request to omit commit attribution. Pull request attribution follows normal
/// precedence.
fn attribution<'a>(result: &mut Value<'a>, sources: &[Value<'a>]) {
    choose_text(result, sources, &["attribution", "commit"], "");
    choose_bool(result, sources, &["includeCoAuthoredBy"], false);
}
