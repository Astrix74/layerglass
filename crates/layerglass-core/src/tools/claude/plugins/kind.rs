//! The plugins tab groups rows by marketplace. Each plugin has one row showing whether it's
//! enabled, with its entire folder in the detail view.
//!
//! The `setup` function in `tools/claude/mod.rs` calls `kind` after reading other kinds so the
//! folder can show what each file defines. When reading a project, `project/kinds.rs` calls
//! `kind_in_project`.
//!
//! See <https://code.claude.com/docs/en/plugins/loading> and
//! <https://code.claude.com/docs/en/plugins/manifest-reference>.

use std::collections::HashMap;

use super::{Plugin, Registry};
use crate::format::json::Node;
use crate::fs::paths::Roots;
use crate::model::{self, Detail, Group, Item, Kind, KindId, PluginState, Source, Written};
use crate::reading::Builder;
use crate::reading::folder_tree;

/// Manifest keys omitted from the field list. Declared components such as skills, hooks, and MCP
/// servers have their own rows and their files appear in the folder. The row itself shows `name`,
/// `version`, and `description`. The `source` and `strict` keys determine the load location and
/// conflicts, which the status and folder already reflect. Only editors use `$schema`. The
/// components module retains components under `experimental` and other fields.
const NOT_FIELDS: [&str; 18] = [
    "$schema",
    "name",
    "version",
    "description",
    "skills",
    "commands",
    "agents",
    "hooks",
    "mcpServers",
    "lspServers",
    "outputStyles",
    "workflows",
    "source",
    "strict",
    "experimental",
    "settings",
    "themes",
    "monitors",
];

/// Creates one row on the plugins tab per plugin in `registry`. The `defined` map links file IDs to
/// item IDs so the folder tree can label each file with the item it defines. The `unread` list
/// contains malformed settings files whose switches can't be read.
pub(crate) fn kind(
    roots: &Roots,
    registry: &Registry,
    defined: &HashMap<String, String>,
    unread: Vec<String>,
    b: &mut Builder,
) -> Kind {
    let items = registry
        .plugins
        .iter()
        .map(|plugin| item(roots, plugin, defined, b))
        .collect();
    Kind {
        id: KindId::Plugins,
        files: Vec::new(),
        items,
        unread,
    }
}

/// Lists every plugin in `here`, including inactive copies, with the project as its source.
pub(crate) fn kind_in_project(roots: &Roots, here: &Registry, b: &mut Builder) -> Kind {
    let mut kind = kind(roots, here, &HashMap::new(), Vec::new(), b);
    for item in &mut kind.items {
        item.source = Source::Project;
    }
    kind
}

/// Builds a plugin row with the description and other fields from the manifest or, if absent, the
/// marketplace entry. The detail view shows the entire plugin folder.
fn item(
    roots: &Roots,
    plugin: &Plugin,
    defined: &HashMap<String, String>,
    b: &mut Builder,
) -> Item {
    // The manifest describes the plugin. The marketplace entry serves as the manifest when there's
    // none.
    let declared = plugin.manifest.as_ref().or(plugin.entry.as_ref());
    let read = declared.and_then(|d| d.opened.json().map(|r| (d, r)));
    let (description, fields) = read
        .as_ref()
        .and_then(|(d, r)| {
            let node: &Node = d.node()?;
            Some((r.text(node.get("description")), r.fields(node, &NOT_FIELDS)))
        })
        .unwrap_or_default();
    // Files for unloaded plugins stay on disk but have no effect.
    b.idle(plugin.state != PluginState::On);
    let components = super::components::fields(plugin, b);
    let folder = plugin
        .root
        .as_deref()
        .and_then(|root| folder_tree::read(roots, root, defined, b));
    b.idle(false);
    // Link the row to the manifest itself. If absent, link to the lines that record the
    // installation or enable the plugin in settings.
    let (file, lines) = match (
        &plugin.manifest,
        plugin.record.as_ref().or(plugin.switched_at.as_ref()),
    ) {
        (Some(manifest), _) => (manifest.opened.file.clone(), None),
        (None, Some((file, lines))) => (file.clone(), Some(*lines)),
        (None, None) => (String::new(), None),
    };
    Item {
        id: plugin.item.clone(),
        group: Group::Plain,
        // Plugins the administrator requires to be enabled count as managed.
        source: if plugin.forced {
            Source::Managed
        } else {
            Source::User
        },
        plugin: None,
        name: plugin.name.clone(),
        file,
        lines,
        detail: Detail::Plugin(model::Plugin {
            plugin_id: plugin.id.clone(),
            marketplace: plugin.marketplace.clone(),
            state: plugin.state,
            version: plugin.version.clone(),
            description,
            fields,
            components,
            record: plugin.record.as_ref().map(|(file, lines)| Written {
                file: file.clone(),
                lines: *lines,
            }),
            switches: plugin.switches.clone(),
            folder,
        }),
    }
}
