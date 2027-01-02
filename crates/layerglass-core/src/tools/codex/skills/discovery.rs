//! Codex skill root discovery and per-skill invocation policy. The host and project share the same
//! traversal.
//! <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/ext/skills/src/loader/discovery.rs>
use crate::model::ReferenceProblem;
use crate::{
    format::{json::Json, yaml},
    fs::disk,
    fs::paths,
    reading::Builder,
};
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};

/// The depth limit applies per root and counts the file itself as one level. Tracks real
/// directories already visited to prevent cycles while retaining other entry points.
const MAX_DEPTH: usize = 6;
/// Maximum directories to visit under one root, matching the official reader's directory budget.
const MAX_DIRECTORIES: usize = 2_000;
/// Limits entries visited across a root, including wide directories. If another entry remains after
/// the budget runs out, Layerglass marks the scan incomplete.
const MAX_ENTRIES: usize = 20_000;

/// Returns only directories that contain SKILL.md. Permission or budget limits prevent Layerglass
/// from guaranteeing a complete scan.
pub(super) fn folders(root: &Path, portable: bool, b: &mut Builder) -> Vec<PathBuf> {
    let mut pending = VecDeque::from([(root.to_owned(), 0)]);
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    let mut remaining = MAX_ENTRIES;
    let depth_limit = if portable { 2 } else { MAX_DEPTH };
    while let Some((dir, depth)) = pending.pop_front() {
        let real = match paths::reference_dir(&dir) {
            Ok(path) => path,
            Err((ReferenceProblem::Missing, _)) if dir == root => continue,
            Err(_) => {
                b.unchecked_directory(&dir);
                continue;
            }
        };
        // Visit each real directory only once to avoid cycles and duplicate listings.
        if !seen.insert(real.clone()) {
            continue;
        }
        if seen.len() > MAX_DIRECTORIES {
            b.unchecked_directory(root);
            break;
        }
        let Ok(entries) = disk::read_dir(&real) else {
            b.unchecked_directory(&dir);
            continue;
        };
        let mut children = Vec::new();
        let mut siblings = crate::fs::read_scope::Entries::default();
        for entry in entries {
            if remaining == 0 {
                b.unchecked_directory(root);
                result.sort();
                return result;
            }
            remaining -= 1;
            let Ok(name) = entry else {
                b.unchecked_directory(&dir);
                continue;
            };
            if name.to_string_lossy().starts_with('.') {
                continue;
            }
            let path = dir.join(&name);
            if name == super::SKILL_FILE && (!portable || depth == 1) {
                if paths::real_file(&path).is_some() {
                    result.push(dir.clone());
                } else {
                    b.unchecked_directory(&path);
                }
            } else if depth + 1 < depth_limit {
                match paths::reference(&path, disk::Seen::Dir, &mut siblings) {
                    Ok(_) => children.push(path),
                    Err((ReferenceProblem::WrongType, _)) => {}
                    Err(_) => b.unchecked_directory(&path),
                }
            }
        }
        children.sort_unstable();
        pending.extend(children.into_iter().map(|dir| (dir, depth + 1)));
    }
    result.sort_unstable();
    result
}

/// Only an explicit false value restricts implicit invocation.
/// https://developers.openai.com/codex/skills/
pub(super) fn manual_only(dir: &Path, b: &mut Builder) -> bool {
    let path = dir.join("agents/openai.yaml");
    if paths::real_file(&path).is_none() {
        return false;
    }
    let file = b.file(&path);
    b.text(&file)
        .and_then(|s| yaml::parse(s, 0).ok())
        .is_some_and(|yaml| {
            matches!(
                yaml.get("policy")
                    .and_then(|p| p.get("allow_implicit_invocation"))
                    .map(|n| &n.value),
                Some(Json::Bool(false))
            )
        })
}
