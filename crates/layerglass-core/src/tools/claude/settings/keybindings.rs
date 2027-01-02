//! The settings tab groups shortcuts by context, with one row per keystroke in `keybindings.json`.
//!
//! When `kind` in `settings/mod.rs` encounters a shortcuts file, it calls `items`. For full-file
//! annotations, `labels` in `keys.rs` delegates to `labels` here.
//!
//! See <https://code.claude.com/docs/en/keybindings>.

use std::collections::HashSet;

use crate::catalog::keybindings::action_sentence;
use crate::format::json::{self, Json, Member, Node};
use crate::model::ids;
use crate::model::{Detail, Group, Item, Keybinding, Source};
use crate::reading::JsonFile;
use crate::sources::Masker;
use crate::tools::Label;

/// One keystroke in one context in `bindings`.
struct Binding<'n> {
    /// The binding's context, such as `Chat`.
    context: &'n Node,
    member: &'n Member,
    /// The same keystroke is bound again later in this context. Assumes the later binding wins, as
    /// with duplicate keys.
    replaced: bool,
}

/// Lists every keystroke in every context in file `node` in declaration order and flags bindings
/// overridden later. The file has the form `{"bindings": [{"context": "Chat", "bindings": {"key":
/// "action"}}]}`. Skips blocks without a context or binding map.
fn bindings(node: &Node) -> Vec<Binding<'_>> {
    let Some(Json::Array(blocks)) = node.get("bindings").map(|n| &n.value) else {
        return Vec::new();
    };
    let mut out: Vec<Binding> = Vec::new();
    for block in blocks {
        let (Some(context), Some(map)) = (
            block.get("context").filter(|c| c.as_str().is_some()),
            block.get("bindings").and_then(Node::members),
        ) else {
            continue;
        };
        out.extend(json::last_members(map).into_iter().map(|member| Binding {
            context,
            member,
            replaced: false,
        }));
    }
    // Scan backward so the first occurrence of a keystroke in each context is the effective one. If
    // `insert` returns false, a later binding overrides this one.
    let mut seen = HashSet::new();
    for b in out.iter_mut().rev() {
        b.replaced = !seen.insert((b.context.as_str(), b.member.name.as_str()));
    }
    out
}

/// Derives a shortcut's item ID from the file `file_key`, context, and keystroke.
fn keybinding_id(file_key: &str, context: &str, keystroke: &str) -> String {
    ids::id('i', &["keybinding", file_key, context, keystroke])
}

/// Creates one row per keystroke that hasn't been overridden in the shortcuts file `read`. Masks
/// secrets in both the context and action.
pub(super) fn items(read: &JsonFile) -> Vec<Item> {
    bindings(read.node)
        .into_iter()
        .filter(|b| !b.replaced)
        .map(|b| {
            let m = b.member;
            let context = read.text(Some(b.context)).unwrap_or_default();
            let action = match &m.value.value {
                // A value of `null` unbinds this keystroke, leaving no action.
                Json::Null => None,
                Json::String(s) => Some(read.mask.string(&m.value, s).0),
                // Show other forms as written.
                _ => Some(read.mask.raw(&m.value)),
            };
            Item {
                id: keybinding_id(read.key, b.context.as_str().unwrap_or(""), &m.name),
                group: Group::Keybindings,
                source: Source::User,
                plugin: None,
                name: read.mask.name(m),
                file: read.file.to_owned(),
                lines: Some(read.lines_of(m)),
                detail: Detail::Keybinding(Keybinding { context, action }),
            }
        })
        .collect()
}

/// Annotates each keystroke in the shortcuts file `node` with its action and description.
/// Overridden bindings link to no row. The file path is `file_key`, and `mask` hides secrets in
/// actions.
pub(super) fn labels(file_key: &str, node: &Node, mask: &Masker) -> Vec<Label> {
    bindings(node)
        .into_iter()
        .map(|b| Label {
            at: b.member.name_at.clone(),
            key: b
                .member
                .value
                .as_str()
                .map(|s| mask.string(&b.member.value, s).0),
            note: b.member.value.as_str().and_then(action_sentence),
            item: if b.replaced {
                String::new()
            } else {
                keybinding_id(file_key, b.context.as_str().unwrap_or(""), &b.member.name)
            },
        })
        .collect()
}
