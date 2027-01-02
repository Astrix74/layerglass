//! Merges settings within each managed source first, then selects or combines sources in order of
//! precedence: remote cache, MDM, and file groups. Applies cross-source exceptions separately from
//! restrictions imposed by ordinary settings layers. See managed-settings and settings-reference.

use super::{
    Document, ManagedSource, Rejections, Value, environment, locks, models, validation, values,
};
use crate::format::json::Json;

/// Keys that control managed source selection. On their own, they don't constitute a policy.
const CONTROL: &[&str] = &["managedSourcesBehavior", "wslInheritsWindowsSettings"];
/// Keys read only from the highest-priority policy source even in merge mode. This is the complete
/// list from the official settings-reference.
const HIGHEST_ONLY: &[&[&str]] = &[
    &["apiKeyHelper"],
    &["awsAuthRefresh"],
    &["awsCredentialExport"],
    &["gcpAuthRefresh"],
    &["otelHeadersHelper"],
    &["proxyAuthHelper"],
    &["customHeadersHelper"],
    &["parentSettingsBehavior"],
    &["modelPicker"],
    &["policyHelper"],
    &["permissions", "defaultMode"],
];
/// Values read from all managed sources in both selection modes. Ordinary scalars use the
/// highest-priority source that sets them.
const EVERY_SOURCE: &[&[&str]] = &[
    &["allowAllClaudeAiMcps"],
    &["deniedMcpServers"],
    &["sandbox", "bwrapPath"],
    &["sandbox", "socatPath"],
    &["sandbox", "ripgrep"],
    &["sandbox", "filesystem", "disabled"],
    &["sandbox", "network", "strictAllowlist"],
];

/// Resolves all managed files into one effective managed layer. Within each group, merges files
/// from last to first in the order written.
pub(super) fn resolve<'a>(
    documents: &[Document<'a>],
    rejected: &mut Rejections<'a>,
) -> Option<Value<'a>> {
    let groups: Vec<Value<'_>> = [
        ManagedSource::RemoteCache,
        ManagedSource::Mdm,
        ManagedSource::FileGroup,
    ]
    .into_iter()
    .filter_map(|source| {
        let values: Vec<_> = documents
            .iter()
            .filter(|document| document.managed == Some(source))
            .filter_map(|document| Value::read(*document, document.node, &mut Vec::new()))
            .map(|value| validation::managed(value, rejected))
            .collect();
        values::combine(values.iter(), &[], false)
    })
    .collect();
    let merge = groups
        .iter()
        .find(|group| policy(group) || group.get("managedSourcesBehavior").is_some())
        .and_then(|group| group.get("managedSourcesBehavior"))
        .and_then(Value::text)
        == Some("merge");
    let policies: Vec<_> = groups.iter().filter(|group| policy(group)).collect();
    let highest = *policies.first()?;
    let mut result = if merge {
        values::combine(policies.iter().copied(), &[], true)?
    } else {
        highest.clone()
    };
    if merge {
        for path in HIGHEST_ONLY {
            from(&mut result, path, highest);
        }
        locks::managed(&mut result, &groups, highest);
    }
    for path in EVERY_SOURCE {
        combine_at(&mut result, &groups, path);
    }
    environment::merge(&mut result, &groups, highest);
    locks::cross_source(&mut result, &groups);
    models::managed_caps(&mut result, &groups);
    login(&mut result, &groups);
    providers(&mut result, &groups, merge);
    if highest.document.managed == Some(ManagedSource::RemoteCache) {
        result.remove(&["policyHelper"]);
    }
    if let Some(group) = policies.iter().find(|group| {
        group.get("modelOverrides").is_some() || group.get("availableModels").is_some()
    }) {
        from(&mut result, &["modelOverrides"], group);
    }
    Some(result)
}

/// A source qualifies for selection only if it sets at least one policy key other than a control
/// key to a non-null value.
fn policy(value: &Value<'_>) -> bool {
    value.members.iter().any(|member| {
        !CONTROL.contains(&member.written.name.as_str())
            && !matches!(member.value.node.value, Json::Null)
    })
}

/// Takes the entire value at a path from the specified source. Removes the previous merged value if
/// the source lacks that path.
pub(super) fn from<'a>(result: &mut Value<'a>, path: &[&str], source: &Value<'a>) {
    if let Some(value) = source.at_path(path) {
        result.replace(path, value, source);
    } else {
        result.remove(path);
    }
}

/// Merges one path across sources using the usual rules, preserving the original leaves that make
/// up the result.
pub(super) fn combine_at<'a>(result: &mut Value<'a>, sources: &[Value<'a>], path: &[&str]) {
    let Some(first) = sources.iter().find(|source| source.at_path(path).is_some()) else {
        return;
    };
    if let Some(value) = values::combine(
        sources.iter().filter_map(|source| source.at_path(path)),
        path,
        true,
    ) {
        result.replace(path, &value, first);
    }
}

/// Keys only managed sources on this machine can supply. Remote settings for these keys are
/// ignored. See the Scope description for each entry in the settings reference.
const MACHINE_ONLY: &[&str] = &[
    "forceLoginGatewayUrl",
    "gatewayInternalNetworks",
    "enforceAnthropicSignIn",
    "allowNestedModelAccessUnderForceLogin",
    "allowClaudeInChromeWithManagedMcp",
    "inferenceIdpOidc",
    "allowedAdminConsoleOrgUUIDs",
];

/// Prefers the highest-priority policy source on this machine for login keys. Only the two
/// Anthropic login keys fall back to the remote source when missing locally.
fn login<'a>(result: &mut Value<'a>, sources: &[Value<'a>]) {
    let machine = sources.iter().find(|source| {
        source.document.managed != Some(ManagedSource::RemoteCache) && policy(source)
    });
    let remote = sources
        .iter()
        .find(|source| source.document.managed == Some(ManagedSource::RemoteCache));
    for key in MACHINE_ONLY {
        result.remove(&[key]);
        // A source that specifies the login organization no longer uses the admin console's
        // organization list.
        let replaced = *key == "allowedAdminConsoleOrgUUIDs";
        if let Some(source) = machine
            && source.get(key).is_some()
            && !(replaced && source.get("forceLoginOrgUUID").is_some())
        {
            from(result, &[key], source);
        }
    }
    for key in ["forceLoginMethod", "forceLoginOrgUUID"] {
        result.remove(&[key]);
        let source = machine
            .filter(|source| source.get(key).is_some())
            .or_else(|| {
                remote.filter(|source| {
                    key != "forceLoginMethod"
                        || source.get(key).and_then(Value::text) != Some("gateway")
                })
            });
        if let Some(source) = source {
            from(result, &[key], source);
        }
    }
    // A request header command defined alongside the gateway URL takes precedence over a remote
    // command.
    let headers = ["customHeadersHelper"];
    if let Some(source) = machine
        && source.get("forceLoginGatewayUrl").is_some()
        && source.at_path(&headers).is_some()
    {
        from(result, &headers, source);
    }
}

/// Intersects the providers allowed on this machine with the remote list. In first-wins mode,
/// checks only the highest-priority policy source on this machine for the local list.
fn providers<'a>(result: &mut Value<'a>, sources: &[Value<'a>], merge: bool) {
    let machines: Vec<_> = sources
        .iter()
        .filter(|source| {
            source.document.managed != Some(ManagedSource::RemoteCache) && policy(source)
        })
        .collect();
    let machine = if merge {
        machines
            .iter()
            .find(|source| source.get("allowedProviders").is_some())
            .copied()
    } else {
        machines.first().copied()
    };
    let Some(machine) = machine else {
        return;
    };
    let Some(allowed) = machine.get("allowedProviders") else {
        return;
    };
    let remote = sources
        .iter()
        .find(|source| source.document.managed == Some(ManagedSource::RemoteCache))
        .and_then(|source| source.get("allowedProviders"));
    let mut value = allowed.clone();
    if let Some(remote) = remote {
        value.original = false;
        // Both remote and local policies contribute to the result even if the allow lists have no
        // providers in common.
        value.managed_sources |= remote.managed_sources;
        value
            .items
            .retain(|item| remote.items.iter().any(|other| item.text() == other.text()));
    }
    result.replace(&["allowedProviders"], &value, machine);
}

/// `locks` handles all exceptions that let ordinary settings layers tighten restrictions.
pub(super) fn across_scopes<'a>(
    result: &mut Value<'a>,
    layers: &[Value<'a>],
    rejected: &mut Rejections<'a>,
) {
    locks::across_scopes(result, layers, rejected);
}
