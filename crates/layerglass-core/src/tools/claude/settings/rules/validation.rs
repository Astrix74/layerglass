//! Repairs managed values before merging. Processes each source separately and keeps the original
//! `Node` for the original settings rows. See
//! <https://code.claude.com/docs/en/managed-settings#keys-that-fail-closed>. Repaired values share
//! the same tree as ordinary effective values so readers and the project settings table get the
//! same result.

/// Entry types for allow and deny lists.
mod entries;
/// Revokes grants from the same source when a restriction is malformed.
mod grants;
/// Repairs restriction lists one entry at a time and distinguishes an empty list from a missing
/// one.
mod lists;

use super::{Rejections, Value, locks};
use crate::format::json::Json;
use crate::model::{SettingExclusion, Shape};

/// Replacements for invalid managed values under the documented rules. Fixed rules determine each
/// replacement, and `node` retains the original text.
#[derive(Clone, Copy)]
pub(crate) enum Normalized {
    /// The effective boolean for a quoted boolean or invalid switch.
    Boolean(bool),
    /// The fixed restrictive value used for an invalid enum.
    Text(&'static str),
    /// The empty list used for an invalid allow list. A merge can still add entries from other
    /// permitted sources.
    List,
}

/// Repairs one managed file and returns an effective tree that retains the original nodes and their
/// sources.
pub(super) fn managed<'a>(mut value: Value<'a>, rejected: &mut Rejections<'a>) -> Value<'a> {
    // The document root is a parsed object. Record the file and reason for each excluded child key
    // at the point of removal.
    let _ = repair(&mut value, &mut Vec::new(), rejected);
    value
}

/// Repairs one node by its full key path. If the value can't be used, returns the reason so the
/// caller can remove the original value.
fn repair<'a>(
    value: &mut Value<'a>,
    path: &mut Vec<&'a str>,
    rejected: &mut Rejections<'a>,
) -> Result<(), SettingExclusion> {
    // `attribution` also accepts false to disable all attribution. See
    // settings-reference#attribution.
    if path.as_slice() == ["attribution"] && value.boolean() == Some(false) {
        return Ok(());
    }
    if path.as_slice() == ["strictPluginOnlyCustomization"] {
        plugin_surfaces(value);
        return Ok(());
    }
    if let Some(strict) = locks::strict_boolean(path) {
        return boolean(value, path, strict)
            .then_some(())
            .ok_or(SettingExclusion::ManagedBoolean);
    }
    if let Some((allowed, fallback)) = text_rule(path) {
        if !value.text().is_some_and(|text| allowed.contains(&text)) {
            value.normalize(Normalized::Text(fallback));
        }
        return Ok(());
    }
    if matches!(
        path.as_slice(),
        ["forceLoginOrgUUID" | "allowedAdminConsoleOrgUUIDs"]
    ) {
        if value.text().is_none()
            && !(value.shape() == Shape::List
                && value.items.iter().all(|item| item.text().is_some()))
        {
            value.normalize(Normalized::List);
        }
        return Ok(());
    }
    if path.as_slice() == ["enabledPlugins"] {
        return plugin_switches(value)
            .then_some(())
            .ok_or(SettingExclusion::ManagedValue);
    }
    if let Some(keep) = lists::repair(value, path) {
        return keep.then_some(()).ok_or(SettingExclusion::ManagedValue);
    }
    if object_block(path) && value.shape() != Shape::Map {
        return Err(SettingExclusion::ManagedValue);
    }
    let mut original = value.original;
    value.members.retain_mut(|member| {
        path.push(&member.written.name);
        let result = repair(&mut member.value, path, rejected);
        path.pop();
        let keep = result.is_ok();
        if let Err(reason) = result {
            rejected.insert((member.document.file, member.value.node.start), reason);
        }
        original &= keep && member.value.original;
        keep
    });
    value.original = original;
    grants::withhold(value, path, rejected);
    Ok(())
}

/// Managed boolean locks accept quoted booleans. Other invalid values default to the restrictive
/// value, with separate exceptions for disabling all hooks and requiring the sandbox at startup.
fn boolean(value: &mut Value<'_>, path: &[&str], strict: bool) -> bool {
    if value.boolean().is_some() {
        return true;
    }
    // An invalid `disableAllHooks` value must leave the administrator's own hooks alone.
    if path == ["disableAllHooks"] {
        return false;
    }
    let quoted = match value.text() {
        Some("true") => Some(true),
        Some("false") => Some(false),
        _ => None,
    };
    if quoted.is_none() && path == ["sandbox", "failIfUnavailable"] {
        return false;
    }
    value.normalize(Normalized::Boolean(quoted.unwrap_or(strict)));
    true
}

/// Valid values and fallbacks for enums with strict rules. Each set of values comes from its entry
/// in settings-reference.
fn text_rule(path: &[&str]) -> Option<(&'static [&'static str], &'static str)> {
    match path {
        ["disableAutoMode" | "disableDeepLinkRegistration"]
        | [
            "permissions",
            "disableAutoMode" | "disableBypassPermissionsMode",
        ] => Some((&["disable"], "disable")),
        ["permissions", "defaultMode"] => Some((
            &[
                "default",
                "manual",
                "acceptEdits",
                "plan",
                "auto",
                "dontAsk",
                "bypassPermissions",
            ],
            "default",
        )),
        ["worktree", "bgIsolation"] => Some((&["worktree", "none"], "worktree")),
        ["availableModelsMatch"] => Some((&["prefix", "exact"], "exact")),
        ["crossSessionInbound"] => Some((&["accept", "hold", "refuse"], "refuse")),
        ["feedbackDrafts"] => Some((&["notify", "quiet", "off"], "off")),
        ["askUserQuestionTimeout" | "dialogExpiry"] => {
            Some((&["60s", "5m", "10m", "never"], "never"))
        }
        [
            "sandbox",
            "credentials",
            "sigv4",
            "streaming" | "presigned" | "sigv4a",
        ] => Some((&["deny", "passthrough"], "deny")),
        _ => None,
    }
}

/// Checks original configuration values against the same enum tables. If no enum rule applies,
/// keeps the original value and its existing explanation.
pub(crate) fn valid_text(path: &[&str], value: &crate::model::Value) -> bool {
    text_rule(path).is_none_or(|(allowed, _)| {
        value.shape == Shape::String && allowed.contains(&value.text.as_str())
    })
}

/// These blocks are validated field by field. A non-object has no fields to repair, so the block
/// from this source is removed.
fn object_block(path: &[&str]) -> bool {
    matches!(
        path,
        ["permissions" | "autoMode" | "worktree" | "attribution" | "sandbox"]
            | ["sandbox", "network" | "filesystem" | "credentials"]
            | ["sandbox", "credentials", "sigv4"]
            | ["sandbox", "network", "tlsTerminate"]
    )
}

/// Plugin restrictions accept a boolean or a list of surface names. Unknown names restrict no
/// surfaces. An invalid value for the entire setting restricts all surfaces.
fn plugin_surfaces(value: &mut Value<'_>) {
    match value.shape() {
        Shape::List => {
            let before = value.items.len();
            value
                .items
                .retain(|item| matches!(item.text(), Some("skills" | "agents" | "hooks" | "mcp")));
            value.original &= before == value.items.len();
        }
        _ if value.boolean().is_some() => {}
        _ => value.normalize(Normalized::Boolean(true)),
    }
}

/// Removes invalid plugin switch entries so other sources can still supply a valid switch for the
/// plugin. An empty object is valid.
fn plugin_switches(value: &mut Value<'_>) -> bool {
    if value.shape() != Shape::Map {
        return false;
    }
    let before = value.members.len();
    value.members.retain(|member| {
        entries::plugin_id(&member.written.name) && matches!(member.value.node.value, Json::Bool(_))
    });
    value.original &= before == value.members.len();
    before == 0 || !value.members.is_empty()
}

#[cfg(test)]
#[path = "../../../../../tests/unit/tools/claude/settings_validation.rs"]
mod tests;
