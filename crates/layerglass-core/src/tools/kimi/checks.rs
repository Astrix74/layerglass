//! Checks beyond the field table cover permission rule syntax, skill switches and IDs for runtime
//! environments and remote hosts. Each function returns the location of any error within the
//! section.
use serde_json::Value;

/// Permission rules require a match in the form `tool` or `tool(query)`.
/// <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/agent/permissionRules/permissionConfig.ts>
pub(super) fn rules(value: &Value) -> Option<Vec<String>> {
    for key in ["rules", "deny", "allow", "ask"] {
        let Some(entry) = value.get(key) else {
            continue;
        };
        if let Some(items) = entry.as_array() {
            if let Some(n) = items.iter().position(|rule| !pattern(rule)) {
                return Some(vec![key.to_owned(), n.to_string()]);
            }
        } else if !pattern(entry) {
            return Some(vec![key.to_owned()]);
        }
    }
    None
}

/// With `tool`, checks `match` or `pattern` as optional arguments, preferring `match`. Without
/// `tool`, checks `pattern` as the entire expression.
fn pattern(rule: &Value) -> bool {
    let text = |key: &str| rule.get(key).and_then(Value::as_str);
    let written = match text("tool") {
        Some(tool) => match text("match").or(text("pattern")) {
            Some(arguments) => format!("{tool}({arguments})"),
            None => tool.to_owned(),
        },
        None => text("pattern").unwrap_or_default().to_owned(),
    };
    valid_pattern(&written)
}

/// Persisted project rules use `pattern` directly without expanding the shorthand allowed in user
/// configuration.
/// <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/agent/permissionRules/permissionRuleSchema.ts#L13-L29>
pub(super) fn valid_pattern(written: &str) -> bool {
    let written = written.trim();
    match written.split_once('(') {
        Some((tool, _)) => !tool.is_empty() && written.ends_with(')'),
        None => !written.is_empty(),
    }
}

/// Each `skills.config` entry specifies exactly one of `name` and `path`.
pub(super) fn switches(value: &Value) -> Option<Vec<String>> {
    let items = value.get("config")?.as_array()?;
    let n = items
        .iter()
        .position(|item| item.get("name").is_some() == item.get("path").is_some())?;
    Some(vec!["config".to_owned(), n.to_string()])
}

/// Environment IDs have restrictions. The default environment must point to an entry that specifies
/// `defaultCwd`.
pub(super) fn environments(value: &Value) -> Option<Vec<String>> {
    const ID_LENGTH: usize = 64;
    let entries = value.as_object()?;
    let wrong = entries.keys().find(|id| {
        *id != "default"
            && (id.trim() != id.as_str()
                || id.is_empty()
                || id.encode_utf16().count() > ID_LENGTH
                || *id == "local")
    });
    if let Some(id) = wrong {
        return Some(vec![id.clone()]);
    }
    let default = entries.get("default")?.as_str()?;
    let ready = default != "default"
        && entries
            .get(default)
            .is_some_and(|entry| entry.get("defaultCwd").is_some());
    (!ready).then(|| vec!["default".to_owned()])
}

/// Remote host IDs, addresses and names.
pub(super) fn hosts(value: &Value) -> Option<Vec<String>> {
    const LENGTH: usize = 64;
    for (id, host) in value.as_object()? {
        let letters = |c: char| c.is_ascii_alphanumeric();
        let named = id.len() <= LENGTH
            && id.starts_with(letters)
            && id.chars().all(|c| letters(c) || "._-".contains(c));
        if !named {
            return Some(vec![id.clone()]);
        }
        let text = |key: &str| host.get(key).and_then(Value::as_str).unwrap_or_default();
        if text("host").starts_with('-') {
            return Some(vec![id.clone(), "host".to_owned()]);
        }
        if text("name").encode_utf16().count() > LENGTH {
            return Some(vec![id.clone(), "name".to_owned()]);
        }
    }
    None
}
