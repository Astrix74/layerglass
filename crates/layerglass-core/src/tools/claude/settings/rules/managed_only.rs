//! Keys that accept only managed values when a switch is on, and the other sources that switch
//! blocks. `locks` applies these rules last when merging ordinary settings layers.

use super::{Rejections, Value, managed, scope};
use crate::model::{SettingExclusion, Source};

/// When an administrator sets the switch on the left to `true`, the keys on the right take only
/// managed values. See
/// <https://code.claude.com/docs/en/managed-settings#keys-only-a-managed-source-can-set>.
/// Currently, only the 2.1.345 release notes mention `allowManagedExcludedCommandsOnly`.
const LOCKS: &[(&[&str], &[&[&str]])] = &[
    (
        &["allowManagedPermissionRulesOnly"],
        &[
            &["permissions", "allow"],
            &["permissions", "ask"],
            &["permissions", "deny"],
            &["permissions", "additionalDirectories"],
        ],
    ),
    (
        &["allowManagedHooksOnly"],
        &[&["hooks"], STATUS_LINE, FILE_SUGGESTION],
    ),
    (&["allowManagedMcpServersOnly"], &[&["allowedMcpServers"]]),
    (
        &["sandbox", "network", "allowManagedDomainsOnly"],
        &[
            &["sandbox", "network", "allowedDomains"],
            &["sandbox", "network", "httpProxyPort"],
            &["sandbox", "network", "socksProxyPort"],
        ],
    ),
    (
        &["sandbox", "filesystem", "allowManagedReadPathsOnly"],
        &[&["sandbox", "filesystem", "allowRead"]],
    ),
    (
        &["sandbox", "allowManagedExcludedCommandsOnly"],
        &[&["sandbox", "excludedCommands"]],
    ),
];
/// The status line and file suggestion commands follow the hook switch. See
/// <https://code.claude.com/docs/en/settings-reference#status-line-and-file-suggestion-gates>.
const STATUS_LINE: &[&str] = &["statusLine"];
/// See `STATUS_LINE`.
const FILE_SUGGESTION: &[&str] = &["fileSuggestion"];

/// Checks each switch and replaces restricted keys with their managed values, removing keys with no
/// managed value. Records each blocked value and the key that blocked it in `rejected`.
pub(super) fn apply<'a>(
    result: &mut Value<'a>,
    layers: &[Value<'a>],
    rejected: &mut Rejections<'a>,
) {
    let admin = layers
        .iter()
        .find(|layer| layer.document.source == Source::Managed);
    let all_off = ["disableAllHooks"];
    let hooks_off = result.at_path(&all_off).and_then(Value::boolean);
    let mut only = |path: &[&str], by: &[&str]| {
        match admin {
            Some(admin) => managed::from(result, path, admin),
            None => result.remove(path),
        }
        for layer in layers {
            if layer.document.source != Source::Managed {
                block(layer, path, by, rejected);
            }
        }
    };
    // Disabling all hooks blocks status line and file suggestion commands from user, project, and
    // local settings.
    if hooks_off == Some(true) {
        only(STATUS_LINE, &all_off);
        only(FILE_SUGGESTION, &all_off);
    }
    let Some(admin) = admin else {
        return;
    };
    for (lock, paths) in LOCKS {
        if admin.at_path(lock).and_then(Value::boolean) == Some(true) {
            for path in *paths {
                only(path, lock);
            }
        }
    }
    if let Some(by) = filesystem_kept(admin) {
        only(&["sandbox", "filesystem", "disabled"], by);
    }
    let headers = ["env", "ANTHROPIC_CUSTOM_HEADERS"];
    if admin.at_path(&headers).is_some() {
        only(&["customHeadersHelper"], &headers);
    }
    // On machines with managed settings, only the administrator determines plugin order.
    for path in [["prependPlugins"], ["appendPlugins"]] {
        managed::from(result, &path, admin);
    }
    // When the administrator disables all hooks, even the managed status line and file suggestion
    // commands don't run.
    if admin.at_path(&all_off).and_then(Value::boolean) == Some(true) {
        for path in [STATUS_LINE, FILE_SUGGESTION] {
            result.remove(path);
            block(admin, path, &all_off, rejected);
        }
    }
}

/// Records which key blocks `path` in `layer`.
pub(super) fn block<'a>(
    layer: &Value<'a>,
    path: &[&str],
    by: &[&str],
    rejected: &mut Rejections<'a>,
) {
    if let Some(value) = layer.at_path(path) {
        let key = by.join(".");
        rejected.insert(
            (value.document.file, value.node.start),
            SettingExclusion::LockedBy { key },
        );
    }
}

/// Returns the managed setting that prevents other sources from disabling filesystem isolation. The
/// administrator can set `sandbox.filesystem`, deny reads of a credential file, or select standard
/// credential protection. See
/// <https://code.claude.com/docs/en/settings-reference#sandbox-filesystem-disabled>.
pub(super) fn filesystem_kept(admin: &Value<'_>) -> Option<&'static [&'static str]> {
    let credentials: &[&str] = &["sandbox", "credentials", "files"];
    let preset: &[&str] = &["sandbox", "credentials", "preset"];
    if admin.at_path(&["sandbox", "filesystem"]).is_some() {
        Some(&["sandbox", "filesystem"])
    } else if admin.at_path(credentials).is_some_and(|list| {
        list.items
            .iter()
            .any(|entry| scope::mode(entry.node) == Some("deny"))
    }) {
        Some(&["sandbox", "credentials", "files"])
    } else if admin.at_path(preset).and_then(Value::text) == Some("standard") {
        Some(&["sandbox", "credentials", "preset"])
    } else {
        None
    }
}
