//! MCP servers that apply to every project come from managed settings, personal configuration, and
//! plugins. Project servers are in `in_project.rs`. The reader in `server.rs` turns a server
//! definition into a row. The rules in `settle.rs` determine which server takes precedence when
//! names or destinations match.
//!
//! The `setup` function in `tools/claude/mod.rs` calls `kind`. When reading a project,
//! `project/kinds.rs` calls `in_project`.
//!
//! See <https://code.claude.com/docs/en/mcp> ("MCP installation scopes", "Plugin-provided MCP
//! servers", and "Use dynamic headers"), <https://code.claude.com/docs/en/managed-mcp> ("Exclusive
//! control with managed-mcp.json" and "Provide servers through managed settings"),
//! <https://code.claude.com/docs/en/plugins/manifest-reference> (`mcpServers`), and
//! <https://code.claude.com/docs/en/plugins/components> ("MCP servers").

/// Per-server approval for project servers and plugins in project directories.
mod approval;
/// Servers added by the project and whether each server connects in this project.
mod in_project;
/// Managed allow and deny lists and checks on server structure.
mod rules;
/// Reads each server in a file into a separate row.
mod server;
/// Determines which server takes precedence when names or destinations match.
mod settle;

use std::path::{Path, PathBuf};

pub(crate) use in_project::in_project;
use server::{WRAPPER, from_file, servers, under_key};

use super::plugins::{Part, Plugin, Registry};
use super::settings::{Effective, Files};
use crate::fs::paths::{self, Roots};
use crate::model::{Detail, Item, Kind, KindId, McpOff, Source};
use crate::reading::Builder;

/// A file or key containing servers and the source of those servers.
struct Origin<'a> {
    /// The source can be managed, personal, project, local, or plugin.
    source: Source,
    /// For plugin servers, the plugin, its directory, and its data directory. In commands,
    /// `${CLAUDE_PLUGIN_ROOT}` and `${CLAUDE_PLUGIN_DATA}` refer to those two directories,
    /// respectively.
    plugin: Option<(&'a Plugin, &'a Path, PathBuf)>,
    /// The project key under which the global configuration file records the server. This key forms
    /// part of the server's identity. Empty otherwise.
    project: &'a str,
    /// The combined settings for the current tool or project page. List comparisons use the
    /// original values.
    effective: &'a Effective<'a>,
    /// The server comes from managedMcpServers and follows that key's remote connection format and
    /// allow list exceptions.
    provided: bool,
}

/// Lists MCP servers on the tool page. Managed servers come from `managed-mcp.json` and the
/// `managedMcpServers` setting. Personal servers come from the top-level `mcpServers` key in the
/// global configuration file. Enabled plugins in `registry` can also supply servers. With
/// `managed-mcp.json` in effect, only managed servers connect. A personal server won't connect if
/// the administrator supplies one with the same name. The setup directory is `home` and its
/// settings files are in `files`. Files that can't be read as JSON go in `unread`.
pub(crate) fn kind(
    roots: &Roots,
    home: &Path,
    files: &Files,
    effective: &Effective,
    registry: &Registry,
    b: &mut Builder,
) -> Kind {
    let mut items = Vec::new();
    let mut unread = Vec::new();
    let managed = Origin {
        source: Source::Managed,
        plugin: None,
        project: "",
        effective,
        provided: false,
    };
    let exclusive = exclusive_file(roots);
    if paths::real_file(&exclusive).is_some() {
        items.extend(from_file(roots, &exclusive, &managed, &mut unread, b));
    }
    let only_managed = only_managed(roots, b);
    // Names in `managed-mcp.json`.
    let from_exclusive: Vec<String> = items
        .iter()
        .filter(|item| settle::managed_definition(item))
        .map(|item| item.name.clone())
        .collect();
    // Servers in this file override servers with the same name in settings. Later managed settings
    // files override earlier ones (see "Provide servers through managed settings" in managed-mcp).
    unread.extend(files.managed.iter().filter(|id| b.is_broken(id)).cloned());
    for member in effective
        .get(&["managedMcpServers"])
        .into_iter()
        .flat_map(|value| &value.members)
    {
        let Some(opened) = b.open(member.value.document.file) else {
            continue;
        };
        let Some(read) = opened.json() else {
            continue;
        };
        if member.value.node.members().is_some() {
            let at = [crate::format::json::Step::Name(
                "managedMcpServers".to_owned(),
            )];
            let provided = Origin {
                source: Source::Managed,
                plugin: None,
                project: "",
                effective,
                provided: true,
            };
            let item = server::server(roots, &read, member.written, &at, &provided, b);
            if !from_exclusive.contains(&item.name) {
                items.push(item);
            }
        }
    }
    // All server names supplied by the administrator.
    let managed_names: Vec<String> = items
        .iter()
        .filter(|item| settle::managed_definition(item))
        .map(|item| item.name.clone())
        .collect();
    if let Some(id) = &files.global {
        unread.extend(b.is_broken(id).then(|| id.clone()));
        if let Some(opened) = b.open(id) {
            let personal = Origin {
                source: Source::User,
                plugin: None,
                project: "",
                effective,
                provided: false,
            };
            items.extend(under_key(roots, &opened, WRAPPER, &personal, b));
        }
    }
    for (plugin, root) in registry.on() {
        let origin = Origin {
            source: Source::Plugin,
            plugin: Some((plugin, root, plugin.data_dir(home))),
            project: "",
            effective,
            provided: false,
        };
        items.extend(plugin_servers(roots, plugin, root, &origin, &mut unread, b));
    }
    // Flag servers that can't connect because the administrator allows only managed servers or
    // provides a server with the same name.
    for item in &mut items {
        let personal = item.source == Source::User;
        let replaced = personal && managed_names.contains(&item.name);
        // Preserve any existing configuration error that prevents the server from connecting.
        if let Detail::McpServer(server) = &mut item.detail
            && item.source != Source::Managed
            && server.off != Some(McpOff::UrlWithoutType)
        {
            server.off = server.off.or(if only_managed {
                Some(McpOff::ManagedOnly)
            } else if replaced {
                Some(McpOff::Replaced)
            } else {
                None
            });
        }
    }
    settle::settle(&mut items);
    unread.sort();
    unread.dedup();
    Kind {
        id: KindId::Mcp,
        files: Vec::new(),
        items,
        unread,
    }
}

/// The platform-specific path to the administrator's `managed-mcp.json`.
fn exclusive_file(roots: &Roots) -> PathBuf {
    super::managed_path(roots, "managed-mcp.json")
}

/// Only servers from this file and managed settings load when the file exists and parses as JSON
/// (see "Exclusive control with managed-mcp.json" in managed-mcp).
fn only_managed(roots: &Roots, b: &mut Builder) -> bool {
    let exclusive = exclusive_file(roots);
    // The `&& { … }` block registers the file and checks whether it parses only if it exists.
    paths::real_file(&exclusive).is_some() && {
        let id = b.file(&exclusive);
        b.loaded(&id).is_some_and(|l| l.node().is_some())
    }
}

/// Reads servers supplied by `plugin` in `root` from `.mcp.json`, then from the manifest and
/// marketplace entry. Later declarations replace servers with the same name (see `mcpServers` in
/// plugins/manifest-reference). Skips server definitions packaged inside `.mcpb` and `.dxt`
/// archives without opening them. The plugin's source is `origin`. Files that can't be read as JSON
/// go in `unread`.
fn plugin_servers(
    roots: &Roots,
    plugin: &Plugin,
    root: &Path,
    origin: &Origin,
    unread: &mut Vec<String>,
    b: &mut Builder,
) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    // Add servers to `out`, replacing any with the same name.
    let mut add = |found: Vec<Item>| {
        for item in found {
            out.retain(|i| i.name != item.name);
            out.push(item);
        }
    };
    let default = root.join(".mcp.json");
    if paths::real_file(&default).is_some() && repository_file_allowed(plugin, root, &default) {
        add(from_file(roots, &default, origin, unread, b));
    }
    for declared in plugin.declared() {
        for part in declared.parts(WRAPPER, root) {
            match part {
                Part::Path(path) => {
                    // Read only JSON files. Both `.mcpb` and `.dxt` are archives.
                    if path.extension().is_some_and(|e| e == "json")
                        && repository_file_allowed(plugin, root, &path)
                    {
                        add(from_file(roots, &path, origin, unread, b));
                    }
                }
                Part::Inline(node, path) => {
                    if let Some(read) = declared.opened.json() {
                        add(servers(roots, &read, node, &path, origin, b));
                    }
                }
            }
        }
    }
    out
}

/// MCP configuration for a plugin in a project directory must resolve to a file inside the plugin
/// directory. Marketplace plugins follow the usual plugin path rules.
fn repository_file_allowed(plugin: &Plugin, root: &Path, path: &Path) -> bool {
    !plugin.repository
        || paths::real_dir(root)
            .zip(paths::real_file(path))
            .is_some_and(|(root, path)| path.starts_with(root))
}
