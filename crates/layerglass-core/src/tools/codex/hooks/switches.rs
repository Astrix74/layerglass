//! Codex uses `[features] hooks` and the managed `allow_managed_hooks_only` switch to decide
//! whether a hook runs. After reading the hooks, `hooks/mod.rs` uses these switches to mark those
//! that won't run.

use crate::format::json::Json;
use crate::model::{Detail, HookOff, Item, Source};
use crate::reading::Builder;
use crate::tools::codex::config::{Effective, Value};
use std::collections::HashSet;

/// Switches that determine whether a hook runs (see "Turn hooks off" and "Managed hooks from
/// `requirements.toml`" in <https://learn.chatgpt.com/docs/hooks>). `[features] hooks` controls all
/// hooks. The value in `requirements.toml` takes precedence and can prevent users from disabling
/// hooks. Otherwise, the nearest configuration that specifies the switch wins. Its old name is
/// `codex_hooks`. The `allow_managed_hooks_only` switch in `requirements.toml` allows only managed
/// hooks.
pub(super) struct Switches {
    /// Only the user configuration layer can store individual preferences. These are separate from
    /// session flags known only at runtime and from trust reviews.
    disabled: HashSet<String>,
    /// Whether `[features] hooks` is enabled after resolution.
    feature_on: bool,
    managed_only: bool,
    /// A managed requirements source can't be read or parsed, so the current switch values can't be
    /// fully determined.
    requirements_unknown: bool,
    /// Some configuration affecting the current enabled state couldn't be read.
    config_unknown: bool,
}

impl Switches {
    /// Reads the hooks feature switch after applying managed requirements (on by default),
    /// `allow_managed_hooks_only` from those requirements (off by default), and individual hooks
    /// disabled in the user's configuration.
    pub(super) fn read(effective: &Effective, b: &Builder) -> Self {
        let feature = |root: Option<&Value>| {
            let root = root?;
            ["hooks", "codex_hooks"]
                .iter()
                .find_map(|name| root.at(&["features", name]).and_then(Value::boolean))
        };
        let feature_on = feature(effective.resolved()).unwrap_or(true);
        let managed_only = effective
            .required()
            .and_then(|root| root.get("allow_managed_hooks_only"))
            .and_then(Value::boolean)
            .unwrap_or(false);
        Self {
            disabled: effective
                .files
                .user
                .as_deref()
                .and_then(|id| b.loaded(id))
                .and_then(|file| file.node()?.get("hooks")?.get("state")?.members())
                .into_iter()
                .flatten()
                .filter(|m| {
                    m.value
                        .get("enabled")
                        .is_some_and(|v| matches!(v.value, Json::Bool(false)))
                })
                .map(|m| m.name.clone())
                .collect(),
            feature_on,
            managed_only,
            requirements_unknown: effective.files.requirements_unknown(),
            config_unknown: effective.files.config_unreadable_for("hooks")
                || effective.files.config_unreadable_for("features"),
        }
    }

    /// Sets the hook's `off` field according to whether the switches prevent it from running.
    /// Returns whether the field changed so the project page can identify hooks that differ.
    pub(super) fn mark(&self, item: &mut Item, b: &Builder) -> bool {
        let Detail::Hook(hook) = &item.detail else {
            return false;
        };
        let disabled = matches!(item.source, Source::User | Source::Project)
            && b.key_of(&item.file)
                .and_then(|path| {
                    super::key::state(&path, &hook.event, hook.group_index, hook.handler_index)
                })
                .is_some_and(|key| self.disabled.contains(&key));
        if !disabled && hook.off == Some(HookOff::InvalidType) {
            return false;
        }
        let off = if self.requirements_unknown {
            Some(HookOff::UnknownRequirements)
        } else if self.config_unknown {
            Some(HookOff::UnknownConfig)
        } else if !self.feature_on {
            Some(HookOff::FeatureOff)
        } else if self.managed_only && item.source != Source::Managed {
            Some(HookOff::CodexManagedOnly)
        } else if disabled {
            Some(HookOff::Disabled)
        } else {
            None
        };
        match &mut item.detail {
            // Count a change only if the new value differs from the original.
            Detail::Hook(hook) if hook.off != off => {
                hook.off = off;
                true
            }
            _ => false,
        }
    }
}
