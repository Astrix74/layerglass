//! Restrictions on shared project and local settings in a repository. These rules determine which
//! values have no effect, which keys can only tighten restrictions, and which restrictions the
//! repository can't undo once the user or administrator imposes them. `scope` calls these rules
//! when reading original values, `mod` before merging, and `locks` during the merge.

use super::{Rejections, Value, managed, managed_only, scope};
use crate::format::json::{Json, Node};
use crate::model::Source;

/// Checks whether this value for a key takes effect in a repository. `None` means the key has no
/// rule specific to its value, so the documented scope applies. See Scope for each entry in
/// <https://code.claude.com/docs/en/settings-reference>.
pub(crate) fn counts(path: &[&str], node: &Node) -> Option<bool> {
    match path {
        // Repository settings can turn these features off but can't turn them on.
        ["remoteControlAtStartup" | "bashEditDiffEnabled"]
        | ["sandbox", "allowNestedUserNamespaces"] => Some(matches!(node.value, Json::Bool(false))),
        ["autoContinueAtUsageLimit"] => Some(true),
        ["permissions", "defaultMode"] => {
            Some(!matches!(node.as_str(), Some("auto" | "bypassPermissions")))
        }
        ["forceLoginMethod"] => Some(node.as_str() != Some("gateway")),
        [
            "spinnerTipsOverride",
            "tipsFile" | "label" | "excludeDefault",
        ]
        | [
            "sandbox",
            "credentials",
            "preset" | "allowPlaintextInject" | "awsPairs" | "sigv4",
        ] => Some(false),
        _ => None,
    }
}

/// Checks whether a list entry takes effect in a repository. Repository settings can deny access to
/// credentials but can't replace them. A tip must be a plain string.
pub(super) fn item_counts(path: &[&str], node: &Node) -> bool {
    match path {
        ["sandbox", "credentials", "files" | "envVars"] => scope::mode(node) != Some("mask"),
        ["spinnerTipsOverride", "tips"] => node.as_str().is_some(),
        _ => true,
    }
}

/// Repository lists and ports that would relax a sandbox required by the administrator.
const LOOSENING: &[&[&str]] = &[
    &["sandbox", "excludedCommands"],
    &["sandbox", "ignoreViolations"],
    &["sandbox", "network", "allowedDomains"],
    &["sandbox", "network", "allowUnixSockets"],
    &["sandbox", "network", "allowMachLookup"],
    &["sandbox", "network", "httpProxyPort"],
    &["sandbox", "network", "socksProxyPort"],
    &["sandbox", "filesystem", "allowWrite"],
];
/// Switches that have no effect when set to `true` in a repository if the administrator requires a
/// sandbox.
const WEAKER: &[&[&str]] = &[
    &["sandbox", "enableWeakerNestedSandbox"],
    &["sandbox", "enableWeakerNetworkIsolation"],
    &["sandbox", "network", "allowAllUnixSockets"],
    &["sandbox", "network", "allowLocalBinding"],
];
/// Switches a repository can't turn off once the user sets them to `true`.
const KEPT_ON: &[&[&str]] = &[&["sandbox", "enabled"], &["sandbox", "failIfUnavailable"]];

/// Before merging, removes sandbox settings from repository layers where the administrator forbids
/// relaxing a restriction. Records which key blocked each setting. See
/// <https://code.claude.com/docs/en/sandbox-admin-config#repository-settings-under-an-admin-required-sandbox>
/// and the description of `sandbox.network.httpProxyPort`.
pub(super) fn limit_sandbox<'a>(
    layers: &mut [Value<'a>],
    rejected: &mut Rejections<'a>,
    directories: Option<(&std::path::Path, &std::path::Path)>,
) {
    let on = |source: Source, path: &[&str], expected: bool| {
        layers
            .iter()
            .filter(|layer| layer.document.source == source)
            .any(|layer| layer.at_path(path).and_then(Value::boolean) == Some(expected))
    };
    let enabled: &[&str] = &["sandbox", "enabled"];
    let domains: &[&str] = &["sandbox", "network", "allowManagedDomainsOnly"];
    let unsandboxed: &[&str] = &["sandbox", "allowUnsandboxedCommands"];
    let strict: &[&str] = &["sandbox", "network", "strictAllowlist"];
    let denied: &[&str] = &["sandbox", "network", "deniedDomains"];
    let no_escape = on(Source::Managed, unsandboxed, false);
    let required = on(Source::Managed, enabled, true)
        .then(|| {
            if no_escape {
                Some(unsandboxed)
            } else {
                on(Source::Managed, domains, true).then_some(domains)
            }
        })
        .flatten();
    let denies = layers.iter().any(|layer| {
        layer.document.source == Source::Managed
            && layer
                .at_path(denied)
                .is_some_and(|list| !list.items.is_empty())
    });
    let ports = if no_escape {
        Some(unsandboxed)
    } else if on(Source::Managed, strict, true) || on(Source::User, strict, true) {
        Some(strict)
    } else {
        denies.then_some(denied)
    };
    let kept: Vec<_> = KEPT_ON
        .iter()
        .filter(|path| on(Source::User, path, true))
        .collect();
    if let Some((home, root)) = directories {
        super::read_paths::filter(layers, rejected, required, home, root);
    }
    for layer in layers
        .iter_mut()
        .filter(|layer| matches!(layer.document.source, Source::Project | Source::Local))
    {
        let mut drop = |path: &[&str], by: &[&str], only: Option<bool>| {
            if only.is_none() || layer.at_path(path).and_then(Value::boolean) == only {
                managed_only::block(layer, path, by, rejected);
                layer.remove(path);
            }
        };
        if let Some(by) = required {
            for path in LOOSENING {
                drop(path, by, None);
            }
            for path in WEAKER {
                drop(path, by, Some(true));
            }
            for path in &kept {
                drop(path, by, Some(false));
            }
        }
        if let Some(by) = ports {
            drop(&["sandbox", "network", "httpProxyPort"], by, None);
            drop(&["sandbox", "network", "socksProxyPort"], by, None);
        }
    }
}

/// Keys that shared project settings can't relax once user settings restrict them, paired with
/// their restrictive values. Local and managed settings still take precedence. The first three come
/// from the 2.1.353 release notes at
/// <https://github.com/anthropics/claude-code/blob/main/CHANGELOG.md>. The settings documentation
/// hasn't caught up yet. The last comes from
/// <https://code.claude.com/docs/en/settings-reference#sandbox-allowunsandboxedcommands>.
const PERSONAL_OVER_PROJECT: &[(&[&str], bool)] = &[
    (&["disableAllHooks"], true),
    (&["disableSkillShellExecution"], true),
    (&["skipWebFetchPreflight"], false),
    (&["sandbox", "allowUnsandboxedCommands"], false),
];
/// Ways to handle incoming cross-session messages, from least to most restrictive.
const INBOUND: [&str; 3] = ["accept", "hold", "refuse"];

/// If the current value comes from shared project settings and the user specifies a stricter value,
/// uses the user's value.
pub(super) fn personal_first<'a>(result: &mut Value<'a>, layers: &[Value<'a>]) {
    let written = |source: Source, path: &[&str]| {
        layers
            .iter()
            .filter(|layer| layer.document.source == source)
            .find(|layer| layer.at_path(path).is_some())
    };
    for (path, strict) in PERSONAL_OVER_PROJECT {
        let higher = [Source::Managed, Source::Local]
            .into_iter()
            .any(|source| written(source, path).is_some());
        if let Some(personal) = written(Source::User, path)
            && !higher
            && personal.at_path(path).and_then(Value::boolean) == Some(*strict)
        {
            managed::from(result, path, personal);
        }
    }
}

/// Keys that project and local settings can restrict further but can't relax.
pub(super) fn tighten<'a>(result: &mut Value<'a>, layers: &[Value<'a>]) {
    let (inside, outside): (Vec<&Value<'a>>, Vec<&Value<'a>>) = layers
        .iter()
        .partition(|layer| matches!(layer.document.source, Source::Project | Source::Local));
    // The repository can disable automatic connection but can't enable it. `scope` has already
    // removed `true`.
    let startup = &["remoteControlAtStartup"][..];
    if let Some(layer) = inside
        .iter()
        .find(|layer| layer.at_path(startup).and_then(Value::boolean) == Some(false))
    {
        managed::from(result, startup, layer);
    }
    // The repository can disable automatic continuation only if neither the user nor the
    // administrator sets it.
    let resume = &["autoContinueAtUsageLimit"][..];
    if let Some(layer) = outside.iter().find(|layer| layer.at_path(resume).is_some()) {
        managed::from(result, resume, layer);
    } else if let Some(member) = result
        .members
        .iter_mut()
        .find(|m| m.written.name == resume[0])
    {
        member.value.normalize(super::Normalized::Boolean(false));
    }
    // Only values stricter than the applicable user or managed setting count. Treat invalid values
    // as `hold`.
    let inbound = &["crossSessionInbound"][..];
    let strictness = |layer: &Value<'a>| {
        let value = layer.at_path(inbound)?;
        let known = INBOUND.iter().position(|word| value.text() == Some(*word));
        Some(known.unwrap_or(1))
    };
    let base = outside.iter().find(|layer| strictness(layer).is_some());
    let limit = base.and_then(|layer| strictness(layer)).unwrap_or(0);
    let stricter = inside
        .iter()
        .filter(|layer| strictness(layer).is_some_and(|value| value > limit))
        .max_by_key(|layer| strictness(layer));
    if let Some(layer) = stricter.or(base) {
        managed::from(result, inbound, layer);
    }
}
