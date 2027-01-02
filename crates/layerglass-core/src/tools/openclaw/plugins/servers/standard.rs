//! Agent Plugins requirements for `mcp.json`. An invalid document leaves the plugin without
//! servers. An invalid server definition affects only that server.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/plugins/bundle-mcp.ts>
use super::SERVERS;
use crate::fs::paths;
use serde_json::{Map, Value};
use std::path::Path;

/// The schema the file must specify.
const SCHEMA: &str = "https://agent-plugins.org/schemas/1.0.0/mcp.schema.json";

/// OpenClaw supplies the variables for the plugin directory and plugin data directory. Servers
/// can't define them.
const FOLDERS: [&str; 2] = ["PLUGIN_ROOT", "PLUGIN_DATA"];

/// Only the schema and servers are allowed at the top level.
pub(super) fn document(data: &Value) -> bool {
    data.as_object()
        .is_some_and(|root| only(root, &["$schema", SERVERS]))
        && data.get("$schema").and_then(Value::as_str) == Some(SCHEMA)
        && data.get(SERVERS).is_some_and(Value::is_object)
}

/// Checks whether a server meets the standard. `folder` is the plugin directory.
pub(super) fn server(node: &Value, folder: &Path) -> bool {
    let Some(fields) = node.as_object() else {
        return false;
    };
    let text = |key: &str| fields.get(key).and_then(Value::as_str);
    match text("type") {
        Some("stdio") => {
            let env = fields.get("env");
            only(fields, &["type", "command", "args", "env", "cwd"])
                && text("command").is_some_and(|text| command(text, folder))
                && fields.get("args").is_none_or(texts)
                && env.is_none_or(named_texts)
                && FOLDERS
                    .iter()
                    .all(|name| env.and_then(|env| env.get(name)).is_none())
                && fields
                    .get("cwd")
                    .is_none_or(|cwd| cwd.as_str().is_some_and(working_directory))
        }
        Some("streamable-http" | "sse") => {
            only(fields, &["type", "url", "headers"])
                && text("url").is_some_and(|url| !url.is_empty())
                && fields.get("headers").is_none_or(named_texts)
        }
        _ => false,
    }
}

/// Checks that all keys are on the allow list.
fn only(fields: &Map<String, Value>, allowed: &[&str]) -> bool {
    fields.keys().all(|key| allowed.contains(&key.as_str()))
}

/// Checks for an array of strings.
fn texts(value: &Value) -> bool {
    value
        .as_array()
        .is_some_and(|items| items.iter().all(Value::is_string))
}

/// Checks for an object whose values are all strings.
fn named_texts(value: &Value) -> bool {
    value
        .as_object()
        .is_some_and(|fields| fields.values().all(Value::is_string))
}

/// A command must be a program name or a path starting with `./` inside the plugin directory.
fn command(text: &str, folder: &Path) -> bool {
    match text.strip_prefix("./") {
        Some(local) => {
            !local.is_empty() && paths::normalize(&folder.join(local)).starts_with(folder)
        }
        None => {
            !text.is_empty() && !text.contains(|c: char| c.is_whitespace() || "/\\".contains(c))
        }
    }
}

/// A working directory path must start with `./` or a variable for the plugin directory or its data
/// directory. It must stay within the corresponding directory.
fn working_directory(text: &str) -> bool {
    let from_folder = || {
        FOLDERS.iter().find_map(|name| {
            let rest = text.strip_prefix(&format!("${{{name}}}"))?;
            (rest.is_empty() || rest.starts_with('/')).then(|| rest.trim_start_matches('/'))
        })
    };
    let Some(local) = text.strip_prefix("./").or_else(from_folder) else {
        return false;
    };
    let root = Path::new("/plugin");
    paths::normalize(&root.join(local)).starts_with(root)
}
