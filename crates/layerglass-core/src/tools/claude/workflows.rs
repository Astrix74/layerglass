//! Each saved dynamic workflow is a `.js` script. Layerglass reads only its `meta` block and never
//! runs the script.
//!
//! In `tools/claude/mod.rs`, `setup` calls `kind`. The project reader in `project/kinds.rs` calls
//! `in_project`. `format/workflow_meta.rs` reads the `meta` block as text only.
//!
//! Official documentation: <https://code.claude.com/docs/en/workflows> ("Save the workflow for
//! reuse" and "Distribute a workflow in a plugin") and
//! <https://code.claude.com/docs/en/plugins/manifest-reference> ("How each key combines with its
//! default location").

use std::path::{Path, PathBuf};

use super::plugins::{Part, Plugin, Registry};
use crate::format::workflow_meta;
use crate::fs::paths;
use crate::fs::walk;
use crate::model::ids;
use crate::model::{Detail, Group, Item, Kind, KindId, Source, Workflow};
use crate::reading::Builder;
use crate::sources::repo;

const EXTENSION: &str = "js";

/// Lists dynamic workflow scripts in `workflows/` under the setup directory `home` and those
/// supplied by enabled plugins in `registry`. The documentation shows only a flat list of files, so
/// the reader assumes subdirectories don't count.
pub(crate) fn kind(home: &Path, registry: &Registry, b: &mut Builder) -> Kind {
    let mut items = Vec::new();
    for path in b.files_in(&home.join("workflows"), EXTENSION) {
        items.push(item(&path, None, b));
    }
    for (plugin, root) in registry.on() {
        for path in plugin_files(plugin, root) {
            items.push(item(&path, Some(plugin), b));
        }
    }
    Kind {
        id: KindId::Workflows,
        files: Vec::new(),
        items,
        unread: Vec::new(),
    }
}

/// Lists workflows from the project directory `dir` and plugins enabled only in this project
/// (`here`) for the project page.
pub(crate) fn in_project(dir: &Path, here: &Registry, b: &mut Builder) -> Kind {
    let mut items: Vec<Item> = Vec::new();
    // Check `.claude/workflows` at every level from the project directory to the repository root.
    // The nearest workflow of each name wins (see workflows).
    for folder in repo::folders_up(b.roots(), dir) {
        for path in b.files_in(&folder.join(".claude/workflows"), EXTENSION) {
            let mut own = item(&path, None, b);
            own.source = Source::Project;
            if !items.iter().any(|i| i.name == own.name) {
                items.push(own);
            }
        }
    }
    for (plugin, root) in here.on() {
        for path in plugin_files(plugin, root) {
            items.push(item(&path, Some(plugin), b));
        }
    }
    Kind {
        id: KindId::Workflows,
        files: Vec::new(),
        items,
        unread: Vec::new(),
    }
}

/// Returns workflow scripts for the plugin in `root`. If the manifest specifies `workflows`, reads
/// the files or directories it lists instead of looking in `workflows/` (see "How each key combines
/// with its default location" in plugins/manifest-reference).
fn plugin_files(plugin: &Plugin, root: &Path) -> Vec<PathBuf> {
    if !plugin.declared().any(|d| d.sets("workflows")) {
        return walk::files_in(&root.join("workflows"), EXTENSION);
    }
    let mut out = Vec::new();
    for declared in plugin.declared() {
        for part in declared.parts("workflows", root) {
            if let Part::Path(path) = part {
                if paths::real_dir(&path).is_some() {
                    out.extend(walk::files_in(&path, EXTENSION));
                } else if paths::real_file(&path).is_some() {
                    out.push(path);
                }
            }
        }
    }
    out
}

/// Builds a row for the workflow script at `path`. `plugin` identifies the plugin that supplies it
/// and is `None` for user workflows. Uses `meta.name` or, if absent, the file name. The command for
/// a plugin workflow must include the plugin name.
fn item(path: &Path, plugin: Option<&Plugin>, b: &mut Builder) -> Item {
    let file = b.file(path);
    // Read from text with secrets masked so all extracted values are already masked.
    let masked = b.loaded(&file).map(|l| l.masked_text()).unwrap_or_default();
    let meta = workflow_meta::read(&masked);
    // A script with `meta.name` set to release-audit runs as /acme-tools:release-audit (see
    // workflows).
    let name = meta.name.unwrap_or_else(|| {
        path.file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    });
    let command = match plugin {
        Some(p) => format!("/{}:{name}", p.namespace),
        None => format!("/{name}"),
    };
    Item {
        id: ids::id('i', &["workflow", &Builder::key(path)]),
        group: Group::Plain,
        source: plugin.map_or(Source::User, |_| Source::Plugin),
        plugin: plugin.map(|p| p.item.clone()),
        name,
        file,
        lines: None,
        detail: Detail::Workflow(Workflow {
            description: meta.description,
            command,
            phases: meta.phases,
        }),
    }
}
