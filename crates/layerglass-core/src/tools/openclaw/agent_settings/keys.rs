//! Agent settings keys with descriptions, keys the code no longer reads and retired keys.
use crate::model::declaration::{Reason, State};
use crate::sources::json::pointer;
use crate::tools::openclaw::{plugins::Verdict, texts::AGENT};
use serde_json::Value;

/// Keys still present in the type but no longer read by any code.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/sessions/settings-manager.ts#L46>
const UNREAD: &[&str] = &[
    "autocompleteMaxVisible",
    "branchSummary",
    "collapseChangelog",
    "defaultModel",
    "defaultProvider",
    "doubleEscapeAction",
    "editorPaddingX",
    "enableSkillCommands",
    "enabledModels",
    "extensions",
    "hideThinkingBlock",
    "httpIdleTimeoutMs",
    "images.autoResize",
    "lastChangelogVersion",
    "markdown",
    "mcpServers",
    "npmCommand",
    "packages",
    "prompts",
    "quietStartup",
    // Session retries are always disabled. Only provider retries take effect.
    "retry.baseDelayMs",
    "retry.enabled",
    "retry.maxRetries",
    "sessionDir",
    "shellCommandPrefix",
    "shellPath",
    "showHardwareCursor",
    "skills",
    "terminal",
    "theme",
    "themes",
    "treeFilterMode",
    "warnings",
];

/// Retired keys. The `skills` key counts only when its value is an object.
/// <https://docs.openclaw.ai/gateway/doctor/config-migrations#session-settings>
const RETIRED: [&str; 4] = ["/queueMode", "/websockets", "/skills", "/retry/maxDelayMs"];

/// Lists each key by expanding the tree to the level where the catalog provides a description.
pub(super) fn keys(path: &mut Vec<String>, value: &Value, found: &mut Vec<Vec<String>>) {
    let names: Vec<&str> = path.iter().map(String::as_str).collect();
    let members = value
        .as_object()
        .filter(|members| names.is_empty() || !members.is_empty() && AGENT.has_keys_under(&names));
    let Some(members) = members else {
        if !matches!(names[..], [] | ["$schema"]) {
            found.push(path.clone());
        }
        return;
    };
    for (key, value) in members {
        path.push(key.clone());
        keys(path, value, found);
        path.pop();
    }
}

/// The outcome for one key in isolation. Defers checking retired forms until the merge.
pub(super) fn judge(path: &[String], data: &Value) -> Verdict {
    let names: Vec<&str> = path.iter().map(String::as_str).collect();
    let known = AGENT.find(&names).is_some() || AGENT.has_keys_under(&names);
    if known || retired(data).any(|key| key == pointer(path)) {
        (State::Selected, Reason::DeclaredHere, None)
    } else if UNREAD.contains(&path.join(".").as_str()) {
        (State::Disabled, Reason::NotRead, None)
    } else {
        (State::Declared, Reason::LoadingNotChecked, None)
    }
}

/// Retired forms in a settings layer, expressed as JSON Pointers.
pub(super) fn retired(data: &Value) -> impl Iterator<Item = &'static str> {
    RETIRED.into_iter().filter(|&key| {
        data.pointer(key)
            .is_some_and(|value| key != "/skills" || value.is_object())
    })
}
