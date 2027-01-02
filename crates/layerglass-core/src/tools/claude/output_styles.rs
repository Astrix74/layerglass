//! Each output style is a Markdown file. The style selected by `outputStyle` in settings is marked
//! "In use".
//!
//! The `setup` function in `tools/claude/mod.rs` calls `kind`. When reading a project,
//! `project/kinds.rs` calls `in_project`. Settings are read later, and `settings/pointers.rs` links
//! the `outputStyle` row to the item here.
//!
//! See <https://code.claude.com/docs/en/output-styles> ("Create a custom output style",
//! "Frontmatter reference", and `force-for-plugin`),
//! <https://code.claude.com/docs/en/plugins/components> ("Themes and output styles"), and
//! <https://code.claude.com/docs/en/plugins/manifest-reference> ("Path-only fields").

use std::path::{Path, PathBuf};

use super::plugins::{Part, Plugin, Registry};
use super::settings::Effective;
use crate::format::markdown;
use crate::fs::paths::{self, Roots};
use crate::fs::walk;
use crate::model::ids;
use crate::model::{Detail, Group, Item, Kind, KindId, OutputStyle, Source};
use crate::reading::Builder;
use crate::reading::frontmatter;
use crate::sources::repo;

/// The row already shows these fields as its name and description, so the field list omits them.
const NOT_FIELDS: [&str; 2] = ["name", "description"];

/// When this field is true in a plugin style's front matter, Claude Code forces that style to
/// override the selection in settings (see output-styles).
const FORCED_FIELD: &str = "force-for-plugin";

/// Lists managed styles, personal styles in `output-styles/` under the setup directory `home`, and
/// styles from enabled plugins. Creates one row per file at this level only and marks the style in
/// use. The combined effective settings are in `effective` and the plugin registry is `registry`.
pub(crate) fn kind(
    roots: &Roots,
    home: &Path,
    effective: &Effective,
    registry: &Registry,
    b: &mut Builder,
) -> Kind {
    // Values are case-sensitive. Only an exact name match selects the style (see output-styles).
    let picked = effective.text("outputStyle");
    let mut items = Vec::new();
    // Read a group of files into items with the same source.
    let mut add_all =
        |paths: Vec<PathBuf>, source: Source, plugin: Option<&Plugin>, b: &mut Builder| {
            for path in paths {
                items.push(item(&path, source, plugin, b));
            }
        };
    let managed = super::managed_path(roots, ".claude/output-styles");
    add_all(b.files_in(&managed, "md"), Source::Managed, None, b);
    add_all(
        b.files_in(&home.join("output-styles"), "md"),
        Source::User,
        None,
        b,
    );
    for (plugin, root) in registry.on() {
        add_all(style_files(plugin, root), Source::Plugin, Some(plugin), b);
    }
    settle_in_use(&mut items, picked);
    Kind {
        id: KindId::OutputStyles,
        files: Vec::new(),
        items,
        unread: Vec::new(),
    }
}

/// Returns the styles added by the project and the styles in this setup whose "In use" status
/// changes on the project page.
///
/// Project additions include styles found from the project directory `dir` up to the repository
/// root, with the nearest match winning by name (see output-styles), and styles from plugins
/// enabled only in this project (`here`). The setup's output styles are in `setup`. The effective
/// `outputStyle` for this project is `picked`.
pub(crate) fn in_project(
    dir: &Path,
    setup: &Kind,
    picked: Option<&str>,
    here: &Registry,
    b: &mut Builder,
) -> (Kind, Vec<Item>) {
    let mut items: Vec<Item> = Vec::new();
    for folder in repo::folders_up(b.roots(), dir) {
        for path in b.files_in(&folder.join(".claude/output-styles"), "md") {
            let style = item(&path, Source::Project, None, b);
            // Read nearby directories first and keep only the nearest style with each name.
            if !items.iter().any(|i| i.name == style.name) {
                items.push(style);
            }
        }
    }
    for (plugin, root) in here.on() {
        for path in style_files(plugin, root) {
            items.push(item(&path, Source::Plugin, Some(plugin), b));
        }
    }
    // Reevaluate which style is in use across the setup and project styles together. Use
    // `split_off` to separate the project additions, leaving the setup styles in `all`.
    let mut all = setup.items.clone();
    let first_own = all.len();
    all.append(&mut items);
    settle_in_use(&mut all, picked);
    let items = all.split_off(first_own);
    let in_use = |item: &Item| matches!(&item.detail, Detail::OutputStyle(s) if s.in_use);
    // Use `zip` to pair each style with its tool page version. Keep only styles whose "In use"
    // status changed.
    let restated = setup
        .items
        .iter()
        .zip(all)
        .filter(|(before, after)| in_use(before) != in_use(after))
        .map(|(_, after)| after)
        .collect();
    let kind = Kind {
        id: KindId::OutputStyles,
        files: Vec::new(),
        items,
        unread: Vec::new(),
    };
    (kind, restated)
}

/// Determines the single style in use. A plugin can force its style to override the selection in
/// settings. If several do, the first loaded wins (see `force-for-plugin` in output-styles).
/// Otherwise, the style name must match `picked` exactly.
///
/// When styles share a name, as in `~/.claude/output-styles/x.md` and the project's
/// `.claude/output-styles/x.md`, the first in `items` wins. The assumed order is managed, personal,
/// plugin, then project. The documentation specifies only that within a project the style nearest
/// the working directory wins. It gives no precedence across managed, personal, and project styles,
/// so we follow skill precedence (managed > personal > project).
fn settle_in_use(items: &mut [Item], picked: Option<&str>) {
    // The index of the first forced style.
    let forcing = items.iter().position(forces_itself);
    // Without a forced style, use the index of the first matching name.
    let chosen = forcing.or_else(|| {
        let picked = picked?;
        items.iter().position(|item| item.name == picked)
    });
    for (at, item) in items.iter_mut().enumerate() {
        let in_use = chosen == Some(at);
        if let Detail::OutputStyle(style) = &mut item.detail {
            style.in_use = in_use;
        }
    }
}

/// Whether this item is a plugin style with `force-for-plugin` set to true.
fn forces_itself(item: &Item) -> bool {
    let Detail::OutputStyle(style) = &item.detail else {
        return false;
    };
    item.plugin.is_some()
        && style
            .fields
            .iter()
            .any(|f| f.name == FORCED_FIELD && markdown::is_true(&f.value.text))
}

/// Lists style files for a plugin in `root`. If the manifest specifies `outputStyles`, skips the
/// default `output-styles/` directory. The declaration can point to files or directories (see
/// "Path-only fields" in plugins/manifest-reference).
fn style_files(plugin: &Plugin, root: &Path) -> Vec<PathBuf> {
    if !plugin.declared().any(|d| d.sets("outputStyles")) {
        return walk::files_in(&root.join("output-styles"), "md");
    }
    let mut out = Vec::new();
    for declared in plugin.declared() {
        for part in declared.parts("outputStyles", root) {
            if let Part::Path(path) = part {
                if paths::real_dir(&path).is_some() {
                    out.extend(walk::files_in(&path, "md"));
                } else if paths::real_file(&path).is_some() {
                    out.push(path);
                }
            }
        }
    }
    out
}

/// Builds a row for the style file at `path`, initially marked as unused. Records its origin in
/// `source` and the plugin supplying it in `plugin`. Uses the front matter's `name` or falls back
/// to the filename. Plugin style names take the form `<plugin>:<name>`.
fn item(path: &Path, source: Source, plugin: Option<&Plugin>, b: &mut Builder) -> Item {
    let file = b.file(path);
    let head = frontmatter::read(b, &file);
    let name = head.text("name").unwrap_or_else(|| {
        path.file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    });
    // Settings select plugin styles by `<plugin>:<name>` (see plugins/components).
    let full = plugin.map_or_else(|| name.clone(), |p| format!("{}:{name}", p.namespace));
    Item {
        id: ids::id('i', &["outputStyle", &Builder::key(path)]),
        group: Group::Plain,
        source,
        plugin: plugin.map(|p| p.item.clone()),
        file,
        lines: None,
        detail: Detail::OutputStyle(OutputStyle {
            description: head.text("description"),
            in_use: false,
            fields: head.fields(&NOT_FIELDS),
        }),
        name: full,
    }
}
