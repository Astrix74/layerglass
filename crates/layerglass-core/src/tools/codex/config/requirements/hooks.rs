//! The structure and directories of managed hooks. If several sources specify a directory for the
//! current platform, their paths must agree. The directory must be available when there are
//! handlers. The checks follow the official Hooks documentation and
//! `requirements_layers::hooks::HookMergeState` and read only local metadata.

use super::super::layers::Layer;
use super::schema::{array, boolean, optional, string, unsigned};
use crate::format::json::{Json, Node};
use crate::fs::paths;
use crate::reading::Builder;
use crate::tools::codex::texts::event_names;
use std::path::PathBuf;

/// The managed script directory field for this system. Directories for other platforms don't count
/// when checking for conflicts.
const DIRECTORY: &str = if cfg!(windows) {
    "windows_managed_dir"
} else {
    "managed_dir"
};

/// Checks directories and event structure in the managed hooks table. Ignores unknown events to
/// match the official deserializer.
pub(super) fn valid(node: &Node) -> bool {
    node.members().is_some()
        && optional(node, "managed_dir", string)
        && optional(node, "windows_managed_dir", string)
        && event_names().all(|event| optional(node, event, |node| array(node, group)))
}

/// A group with an optional matcher and optional handlers. If omitted, `hooks` defaults to an empty
/// list.
fn group(node: &Node) -> bool {
    node.members().is_some()
        && optional(node, "matcher", string)
        && optional(node, "hooks", |node| array(node, handler))
}

/// Checks the handler fields the reader uses. The item reader still lists `prompt` and `agent`
/// handlers as never running.
fn handler(node: &Node) -> bool {
    match node.get("type").and_then(Node::as_str) {
        Some("command") => {
            node.get("command").is_some_and(string)
                && ["commandWindows", "command_windows", "statusMessage"]
                    .iter()
                    .all(|key| optional(node, key, string))
                && optional(node, "async", boolean)
                && optional(node, "includeWorkspaceRoots", boolean)
                && ["timeout", "additionalContextLimit"]
                    .iter()
                    .all(|key| optional(node, key, unsigned))
        }
        Some("mcp_tool") => {
            ["server", "tool"]
                .iter()
                .all(|key| node.get(key).is_some_and(string))
                && optional(node, "input", |node| node.members().is_some())
                && optional(node, "statusMessage", string)
                && optional(node, "includeWorkspaceRoots", boolean)
                && optional(node, "timeout", unsigned)
        }
        Some("prompt" | "agent") => true,
        _ => false,
    }
}

/// Checks the current platform's directory across all sources. Different paths prevent a merge.
/// Matching paths preserve handlers from both sources.
pub(super) fn directories_valid(layers: &[Layer], b: &mut Builder) -> bool {
    let mut directory: Option<PathBuf> = None;
    let mut handlers = false;
    for layer in layers {
        let Some(read) = layer.opened.as_ref().and_then(|opened| opened.json()) else {
            return false;
        };
        let Some(hooks) = read.node.get("hooks") else {
            continue;
        };
        handlers |= has_handlers(hooks);
        if let Some(written) = hooks.get(DIRECTORY).and_then(Node::as_str) {
            let path = PathBuf::from(written);
            if directory.as_ref().is_some_and(|old| old != &path) {
                return false;
            }
            directory = Some(path);
        }
    }
    if !handlers {
        return true;
    }
    let Some(directory) = directory.filter(|path| path.is_absolute()) else {
        return false;
    };
    b.watch_file(directory.clone());
    paths::real_dir(&directory).is_some()
}

/// The managed script directory is required only if at least one known event has a handler.
fn has_handlers(hooks: &Node) -> bool {
    event_names().any(|event| {
        let Some(Json::Array(groups)) = hooks.get(event).map(|node| &node.value) else {
            return false;
        };
        groups.iter().any(|group| matches!(group.get("hooks").map(|node| &node.value), Some(Json::Array(handlers)) if !handlers.is_empty()))
    })
}
