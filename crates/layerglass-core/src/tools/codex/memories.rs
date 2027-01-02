//! Codex stores generated memories in `memories/` or `memories_v2/` and reads and writes both
//! during migration (see "Local memory storage" in
//! <https://learn.chatgpt.com/docs/customization/memories>). The documentation doesn't specify file
//! names, so each directory appears with its actual contents.
//!
//! `tools/codex/mod.rs` calls `kind` to build the Memories tab on the tool page. Each folder gets
//! one row, with its folder tree and the keys that control memory in the detail view.

use std::collections::HashMap;
use std::path::Path;

use super::config::{self, Effective};
use crate::fs::paths::Roots;
use crate::model::ids;
use crate::model::{Detail, Group, Item, Kind, KindId, Memories, Source};
use crate::reading::Builder;
use crate::reading::folder_tree;

/// The two memory subdirectories in the Codex directory.
const FOLDERS: [&str; 2] = ["memories", "memories_v2"];

/// Keys that determine whether Codex uses memory (see "Configure local memories" in
/// <https://learn.chatgpt.com/docs/customization/memories>). Each path lists names from the top
/// level down.
const SWITCHES: [&[&str]; 3] = [
    &["features", "memories"],
    &["memories", "generate_memories"],
    &["memories", "use_memories"],
];

/// Registers existing memory directories in this setup's directory and locates their switches in
/// the effective settings. Items always point to the directories themselves. Their contents load
/// one page at a time on expansion.
pub(super) fn kind(roots: &Roots, home: &Path, effective: &Effective, b: &mut Builder) -> Kind {
    let mut items = Vec::new();
    for name in FOLDERS {
        let path = home.join(name);
        // Memory files define no other items, so pass an empty map instead of annotating files with
        // the items they define.
        let Some(tree) = folder_tree::read(roots, &path, &HashMap::new(), b) else {
            continue;
        };
        items.push(Item {
            id: ids::id('i', &["codexMemories", &Builder::key(&path)]),
            group: Group::Plain,
            source: Source::User,
            plugin: None,
            name: name.to_owned(),
            file: tree.id.clone(),
            lines: None,
            detail: Detail::Memories(Memories {
                folder: tree,
                switches: config::switches(effective, &SWITCHES),
            }),
        });
    }
    Kind {
        id: KindId::CodexMemories,
        files: Vec::new(),
        items,
        unread: Vec::new(),
    }
}
