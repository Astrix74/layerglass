//! Monitors, themes, and settings in plugin details, plus the rules for reading bin files.
//! Structured content retains the original value tree and source. A limited inspection identifies
//! program files for registration as metadata. For path rules, see
//! <https://code.claude.com/docs/en/plugins/manifest-reference>.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::{Plugin, Registry, inside};
use crate::format::json::Json;
use crate::fs::paths;
use crate::model::{Field, Item, Source};
use crate::reading::Builder;
use crate::tools::claude::settings;
use crate::{fs::walk, sources::text};

/// Configuration bundled with the current plugin. Files remain visible when the plugin is disabled.
/// The caller's idle state determines whether they take effect.
pub(super) fn fields(plugin: &Plugin, b: &mut Builder) -> Vec<Field> {
    let Some(root) = plugin.root.as_deref() else {
        return Vec::new();
    };
    register_binaries(root, b);
    let mut fields = monitors(plugin, root, b);
    if plugin.repository {
        for field in &mut fields {
            field.ignored = Some(crate::model::FieldOff::RepositoryMonitor);
        }
    }
    for declared in plugin.declared() {
        let Some(read) = declared.opened.json() else {
            continue;
        };
        if let Some((node, _)) = declared.field("settings") {
            fields.push(Field {
                ignored: None,
                name: "settings".to_owned(),
                value: read.value(node),
            });
        }
        if let Some((node, _)) = declared.field("experimental") {
            for mut field in read.fields(node, &["themes", "monitors"]) {
                field.name = format!("experimental.{}", field.name);
                fields.push(field);
            }
            if node.members().is_none() {
                fields.push(Field {
                    ignored: None,
                    name: "experimental".to_owned(),
                    value: read.value(node),
                });
            }
        }
    }
    if let Some(path) = inside(root, "./settings.json")
        && paths::real_file(&path).is_some()
    {
        file_field(&path, "settings.json", b, &mut fields);
    }
    for path in theme_paths(plugin, root) {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        file_field(&path, &name, b, &mut fields);
    }
    fields
}

/// The full value of a configuration file. Registers even files that can't be read as JSON so the
/// folder view can show the error and original text.
fn file_field(path: &Path, name: &str, b: &mut Builder, fields: &mut Vec<Field>) {
    let file = b.file(path);
    if let Some(opened) = b.open(&file)
        && let Some(read) = opened.json()
    {
        fields.push(Field {
            ignored: None,
            name: name.to_owned(),
            value: read.value(read.node),
        });
    }
}

/// Monitor declarations replace the default file. Registers the default file only if it exists.
/// Reads experimental.monitors in each manifest and accepts the officially supported top-level form
/// too.
fn monitors(plugin: &Plugin, root: &Path, b: &mut Builder) -> Vec<Field> {
    let mut fields = Vec::new();
    let mut declared_any = false;
    let mut files = BTreeSet::new();
    for declared in plugin.declared() {
        let Some((node, _)) = declared.experimental("monitors") else {
            continue;
        };
        declared_any = true;
        match &node.value {
            Json::String(written) => {
                if let Some(path) = inside(root, written)
                    .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
                {
                    files.insert(path);
                }
            }
            Json::Array(_) => {
                if let Some(read) = declared.opened.json() {
                    fields.push(Field {
                        ignored: None,
                        name: "monitors".to_owned(),
                        value: read.value(node),
                    });
                }
            }
            _ => {}
        }
    }
    if !declared_any
        && let Some(path) = inside(root, "./monitors/monitors.json")
        && paths::real_file(&path).is_some()
    {
        files.insert(path);
    }
    for path in files {
        file_field(&path, "monitors", b, &mut fields);
    }
    fields
}

/// Theme declarations replace the default themes directory. Combines files listed in the manifest
/// and marketplace entry and removes duplicate paths.
fn theme_paths(plugin: &Plugin, root: &Path) -> Vec<PathBuf> {
    let mut files = BTreeSet::new();
    let mut declared_any = false;
    for declared in plugin.declared() {
        let Some((node, _)) = declared.experimental("themes") else {
            continue;
        };
        declared_any = true;
        let nodes = match &node.value {
            Json::Array(nodes) => nodes.as_slice(),
            _ => std::slice::from_ref(node),
        };
        for node in nodes {
            let Some(path) = node.as_str().and_then(|written| inside(root, written)) else {
                continue;
            };
            if paths::real_dir(&path).is_some() {
                files.extend(walk::files_in(&path, "json"));
            } else if path.extension().is_some_and(|ext| ext == "json")
                && paths::real_file(&path).is_some()
            {
                files.insert(path);
            }
        }
    }
    if !declared_any {
        files.extend(walk::files_in(&root.join("themes"), "json"));
    }
    files.into_iter().collect()
}

/// Lists themes from enabled plugins. Names combine the plugin namespace and filename slug.
/// Settings reference a theme by prefixing its name with "custom:". In the local Claude Code
/// 2.1.322 executable, `OHt` passes the plugin name followed by a colon to
/// `readThemesFromPathAsync` as the slug prefix.
pub(crate) fn plugin_theme_items(registry: &Registry, b: &mut Builder) -> Vec<Item> {
    let mut items = Vec::new();
    for (plugin, root) in registry.on() {
        for path in theme_paths(plugin, root) {
            let mut item = settings::themes::item(&path, b);
            item.id = crate::model::ids::id('i', &["plugin-theme", &plugin.item, &item.file]);
            item.name = format!("{}:{}", plugin.namespace, item.name);
            item.source = Source::Plugin;
            item.plugin = Some(plugin.item.clone());
            items.push(item);
        }
    }
    items
}

/// Files directly under bin appear on the Bash PATH. Retains metadata for binaries and lets the
/// directory reader register text scripts as usual.
fn register_binaries(root: &Path, b: &mut Builder) {
    let bin = root.join("bin");
    let Some(real) = paths::real_dir(&bin) else {
        return;
    };
    let Ok(entries) = crate::fs::disk::read_dir(&real) else {
        return;
    };
    // Register every binary directly under `bin`, regardless of directory display order.
    let mut names: Vec<_> = entries.flatten().collect();
    names.sort();
    for name in names {
        let path = bin.join(name);
        if paths::real_file(&path).is_some() && text::starts_binary(&path) {
            b.metadata_file(&path);
        }
    }
}
