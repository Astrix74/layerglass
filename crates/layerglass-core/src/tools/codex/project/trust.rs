//! Codex uses different lookup orders for the active project and individual project configuration
//! layers. Both check the resolved path before the original path. Based on
//! <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/project_trust.rs> and
//! <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/loader/mod.rs#L1226-L1253>.

use super::config;
use crate::fs::paths;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Retains empty project records. An empty record ends the active project lookup, but a
/// configuration layer keeps looking for an explicit decision.
pub(super) type Levels<'a> = HashMap<&'a Path, Option<bool>>;

/// Builds a path index once per configuration scanned. The original vector preserves project order
/// from the configuration.
pub(super) fn index(records: &[(PathBuf, Option<bool>)]) -> Levels<'_> {
    records
        .iter()
        .map(|(path, level)| (path.as_path(), *level))
        .collect()
}

/// Reads project records and trust decisions in merged configuration order. Leaves the decision
/// open if `trust_level` is missing or has no clear value.
pub(super) fn records(effective: &config::Effective) -> Vec<(PathBuf, Option<bool>)> {
    let Some(root) = effective.resolved() else {
        return Vec::new();
    };
    let Some(list) = root.get("projects") else {
        return Vec::new();
    };
    list.children
        .iter()
        .filter_map(|child| {
            let dir = PathBuf::from(child.name());
            let level = match child.get("trust_level").and_then(config::Value::as_str) {
                Some("trusted") => Some(true),
                Some("untrusted") => Some(false),
                _ => None,
            };
            dir.is_absolute().then_some((dir, level))
        })
        .collect()
}

/// Checks the current working directory first and checks the main Git checkout only if there's no
/// record. Even an empty record selects the active project.
pub(super) fn active(levels: &Levels, cwd: &Path, repository: Option<&Path>) -> Option<bool> {
    std::iter::once(cwd)
        .chain(repository)
        .find_map(|path| entries(levels, path).next())
        .flatten()
}

/// Finds the first explicit trust decision for `path`. For each layer, `project.rs` checks the
/// directory containing `.codex`, then the configuration root, then the main Git checkout.
pub(super) fn decision(levels: &Levels, path: &Path) -> Option<bool> {
    entries(levels, path).flatten().next()
}

/// Matches POSIX paths case-sensitively and checks the resolved target of a symbolic link before
/// the original path. Returns each record's decision, including an entry for an empty record.
fn entries(levels: &Levels, path: &Path) -> impl Iterator<Item = Option<bool>> {
    let canonical = paths::real_dir(path).filter(|real| real != path);
    [
        canonical.as_deref().and_then(|key| levels.get(key)),
        levels.get(path),
    ]
    .into_iter()
    .flatten()
    .copied()
}
