//! Reads experimental features separately for each launch entry point. Legacy keys supply values
//! for entry points without their own settings.
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/app/flag/experimentalConfig.ts#L28-L59>
use super::configs::Configs;
use crate::model::declaration::{Reason, State};
use crate::sources::Fact;
use serde_json::Value;

/// Checks whether the current client supports a switch. Only the terminal uses the full-screen
/// rendering engine.
pub(super) fn resolve(fact: &mut Fact, path: &[&str], configs: &Configs, desktop: Option<bool>) {
    let Some(&key) = path.last() else {
        return;
    };
    let profile = if desktop == Some(true) {
        "desktop"
    } else {
        "cli"
    };
    let explicit = path.len() == 3;
    let cli_only = matches!(key, "notify_user" | "tui_dom");
    let setting = |profile: &str, key: &str| configs.effective(&["experimental", profile, key]);
    if !explicit {
        let cli = setting("cli", key);
        let gui = setting("desktop", key);
        let replaces = match desktop {
            Some(true) if !cli_only => gui,
            Some(false) => cli,
            _ if gui.is_some() || cli_only => cli,
            _ => None,
        };
        if let Some((source, _)) = replaces {
            fact.set(State::Overridden, Reason::HigherPriority, Some(source.file));
            return;
        }
        if desktop.is_none() && (cli_only || cli.is_some() || gui.is_some()) {
            fact.set(State::Unconfirmed, Reason::EntryPointRequired, None);
            return;
        }
    }
    if explicit && desktop.is_some() && path[1] != profile
        || !explicit && cli_only && desktop == Some(true)
    {
        fact.set(State::Disabled, Reason::NotRead, None);
    } else if matches!(key, "prompt_prediction" | "context_inspector" | "tui_dom")
        && let Some((source, Value::Bool(true))) =
            setting(if explicit { path[1] } else { profile }, "beta")
                .or_else(|| configs.effective(&["experimental", "beta"]))
    {
        fact.set(State::Overridden, Reason::HigherPriority, Some(source.file));
    } else if explicit && desktop.is_none() {
        fact.set(State::Unconfirmed, Reason::EntryPointRequired, None);
    } else if explicit
        && let Some((old, _)) = configs.effective(&["experimental", key])
        && !(cli_only && profile == "desktop")
    {
        fact.set(State::Selected, Reason::HigherPriority, Some(old.file));
    }
}
