//! Determines the roots for Codex configuration, project instructions, and skills. All use the
//! configured markers and look for .git by default. For configuration layers, see
//! <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/loader/mod.rs#L1881-L1914>.
//! For instructions, see
//! <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core/src/agents_md.rs#L233-L258>.
//! For skills, see
//! <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/ext/skills/src/host_roots.rs#L390-L430>.

use super::Effective;
use crate::format::json::Json;
use crate::fs::paths::{self, Roots};
use crate::reading::Builder;
use std::path::{Component, Path, PathBuf};

/// Only a single file name can serve as a root marker or fallback instructions file name. Values
/// that change directories are never used to probe the disk.
pub(in crate::tools::codex) fn filename(name: &str) -> bool {
    let mut parts = Path::new(name).components();
    !name.contains('\0')
        && matches!(parts.next(), Some(Component::Normal(_)))
        && parts.next().is_none()
}

/// Two directory chains from their respective project roots to the working directory. Each reader
/// chooses the chain that fits its purpose.
pub(in crate::tools::codex) struct Folders {
    /// The directory chain for ordinary configuration, rules, and hooks. A .git directory must
    /// contain HEAD to count as a marker.
    pub configuration: Vec<PathBuf>,
    /// The directory chain for AGENTS.md and .agents/skills. The nearest marker identifies the
    /// root.
    pub guidance: Vec<PathBuf>,
}

/// Finds the nearest root of each type in one pass through the ancestors. For each type with no
/// matching marker, reads only the working directory.
pub(in crate::tools::codex) fn folders(
    roots: &Roots,
    dir: &Path,
    effective: &Effective,
    b: &mut Builder,
) -> Folders {
    let configured = effective
        .resolved()
        .and_then(|root| root.get("project_root_markers"));
    let defaults = vec![".git".to_owned()];
    let markers = match configured.map(|value| &value.node.value) {
        Some(Json::Array(values)) => values
            .iter()
            .filter_map(|node| node.as_str())
            .filter(|name| filename(name))
            .map(str::to_owned)
            .collect(),
        _ => defaults,
    };
    let mut ancestors = Vec::new();
    let mut guidance = None;
    let mut configuration = None;
    if !markers.is_empty() {
        'search: for folder in roots.ancestors(dir) {
            ancestors.push(folder.clone());
            for name in &markers {
                let marker = folder.join(name);
                b.watch_named_file(marker.clone());
                let is_dir = paths::real_dir(&marker).is_some();
                if !is_dir && paths::real_file(&marker).is_none() {
                    continue;
                }
                guidance.get_or_insert(ancestors.len());
                if is_dir && name == ".git" {
                    let head = marker.join("HEAD");
                    b.watch_named_file(head.clone());
                    if paths::real_file(&head).is_none() && paths::real_dir(&head).is_none() {
                        continue;
                    }
                }
                configuration = Some(ancestors.len());
                break 'search;
            }
        }
    }
    let chain = |depth: Option<usize>| {
        depth.map_or_else(
            || vec![dir.to_path_buf()],
            |count| ancestors[..count].iter().rev().cloned().collect(),
        )
    };
    Folders {
        configuration: chain(configuration),
        guidance: chain(guidance),
    }
}
