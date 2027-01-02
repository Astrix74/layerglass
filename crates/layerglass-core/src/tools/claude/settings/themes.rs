//! Custom themes appear on the Settings tab, with one row per `.json` file in `themes/`.
//!
//! `settings/mod.rs` calls `items` for theme rows and a map from each slug to its item and file.
//! `settings/in_project.rs` builds its map from available themes. Both let `pointers.rs` link
//! `custom:<slug>` to a theme.
//!
//! Official documentation: <https://code.claude.com/docs/en/terminal-config> ("Create a custom
//! theme").

use std::collections::HashMap;
use std::path::Path;

use super::json_files;
use crate::format::json::{self, Node};
use crate::model::ids;
use crate::model::{Detail, Group, Item, Source, Theme};
use crate::reading::Builder;

/// Reads custom themes from `dir`, the `themes/` directory for this setup, in file name order.
/// Skips hidden files.
///
/// Returns the theme items and a mapping from each slug (the file name without `.json`) to the item
/// ID and file ID so `theme` can link to them. If JSON parsing fails, the row keeps its slug but
/// lacks the theme label, base preset, and color overrides.
pub(super) fn items(b: &mut Builder, dir: &Path) -> (Vec<Item>, HashMap<String, (String, String)>) {
    let mut items = Vec::new();
    let mut slugs = HashMap::new();
    for path in json_files(dir) {
        let theme = item(&path, b);
        slugs.insert(theme.name.clone(), (theme.id.clone(), theme.file.clone()));
        items.push(theme);
    }
    (items, slugs)
}

/// A list row for one theme file. User and plugin themes share the same field parsing and masking.
/// The caller then sets the source.
pub(crate) fn item(path: &Path, b: &mut Builder) -> Item {
    let file = b.file(path);
    let slug = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let opened = b.open(&file);
    let read = opened.as_ref().and_then(|o| o.json());
    // A string field with secrets masked, or `None` if the file can't be parsed as JSON or the
    // field is missing.
    let field = |name: &str| read.as_ref().and_then(|r| r.text(r.node.get(name)));
    // The names of colors changed in `overrides`, in the order written.
    let overrides = read
        .as_ref()
        .and_then(|r| {
            let map = r.node.get("overrides").and_then(Node::members)?;
            Some(
                json::last_members(map)
                    .into_iter()
                    .map(|m| r.mask.name(m))
                    .collect(),
            )
        })
        .unwrap_or_default();
    let id = ids::id('i', &["theme", &Builder::key(path)]);
    let detail = Detail::Theme(Theme {
        label: field("name"),
        base: field("base"),
        overrides,
    });
    Item {
        id,
        group: Group::Themes,
        source: Source::User,
        plugin: None,
        name: slug,
        file,
        lines: None,
        detail,
    }
}
