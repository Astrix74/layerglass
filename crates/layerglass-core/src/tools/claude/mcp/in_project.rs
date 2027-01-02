//! MCP servers added by the project and whether each server connects in this project.
//!
//! When reading a project, `project/kinds.rs` calls `in_project`. The result separates servers
//! added by the project (the MCP kind on the project page) from servers in the setup whose details
//! differ here (in `Project.restated`).
//!
//! See <https://code.claude.com/docs/en/mcp> ("Project scope", "Local scope", "Disable a server
//! without removing it", and "Project server approvals and workspace trust"),
//! <https://code.claude.com/docs/en/managed-mcp>, and
//! <https://code.claude.com/docs/en/settings-reference>.

use std::path::Path;

use super::approval::{Approval, names};
use super::server::{WRAPPER, from_file, servers};
use super::settle::settle;
use super::{Origin, only_managed, plugin_servers};
use crate::format::json::Step;
use crate::fs::paths::{self, Roots};
use crate::model::{Detail, Item, Kind, KindId, McpOff, Source};
use crate::reading::Builder;
use crate::tools::claude::plugins::Registry;
use crate::tools::claude::settings::{Effective, Files};

/// Lists MCP servers on the project page. The project adds servers from `.mcp.json` that require
/// approval to connect (see "Project scope" in mcp), servers recorded under this project in the
/// global configuration file (see "Local scope" in mcp), and servers from plugins enabled only in
/// this project (`here`). Also flags servers in the setup that are disabled here.
///
/// The project directory is `dir`. The tool page's files and plugins are in `files` and `registry`.
/// The settings in `effective` already account for trust rules. The project's plugin settings
/// filter the MCP servers in `setup`. The project's key in the global configuration file is
/// `recorded_as`. Returns the servers the project adds and the status of tool page servers in this
/// project.
// Each argument represents a different part of the setup. Grouping them in a struct would only
// rename them.
#[allow(clippy::too_many_arguments)]
pub(crate) fn in_project(
    roots: &Roots,
    dir: &Path,
    files: &Files,
    effective: &Effective,
    setup: &Kind,
    registry: &Registry,
    here: &Registry,
    recorded_as: &str,
    b: &mut Builder,
) -> (Kind, Vec<Item>) {
    let mut items = Vec::new();
    let mut unread = Vec::new();
    // The setup directory contains the plugin's data directory.
    let home = b.config_dir.clone();
    let home = home.as_path();
    let shared = dir.join(".mcp.json");
    if paths::real_file(&shared).is_some() {
        let origin = Origin {
            source: Source::Project,
            plugin: None,
            project: "",
            effective,
            provided: false,
        };
        let approval = Approval::read(files, effective, recorded_as, b);
        for mut item in from_file(roots, &shared, &origin, &mut unread, b) {
            // Preserve the reason a misconfigured server can't connect, such as a `url` without a
            // `type`. Approval won't make it connect.
            if let Detail::McpServer(server) = &mut item.detail {
                server.off = server.off.or(approval.off(&item.name));
            }
            items.push(item);
        }
    }
    // Servers under `projects.<this project>.mcpServers` in the global configuration file count as
    // local.
    if let Some(opened) = files.global.as_ref().and_then(|id| b.open(id))
        && let Some(read) = opened.json()
        && let Some(map) = read
            .node
            .get("projects")
            .and_then(|p| p.get(recorded_as))
            .and_then(|p| p.get(WRAPPER))
    {
        let origin = Origin {
            source: Source::Local,
            plugin: None,
            project: recorded_as,
            effective,
            provided: false,
        };
        let at = [
            Step::Name("projects".to_owned()),
            Step::Name(recorded_as.to_owned()),
            Step::Name(WRAPPER.to_owned()),
        ];
        items.extend(servers(roots, &read, map, &at, &origin, b));
    }
    for (plugin, root) in here.on() {
        let origin = Origin {
            source: Source::Plugin,
            plugin: Some((plugin, root, plugin.data_dir(home))),
            project: "",
            effective,
            provided: false,
        };
        let approval = Approval::read(files, effective, recorded_as, b);
        for mut item in plugin_servers(roots, plugin, root, &origin, &mut unread, b) {
            if plugin.repository
                && let Detail::McpServer(server) = &mut item.detail
            {
                let name = format!("plugin:{}:{}", plugin.namespace, item.name);
                server.off = server.off.or(approval.off(&name));
            }
            items.push(item);
        }
    }
    let only_managed = only_managed(roots, b);
    // Projects can narrow or expand the lists. Reuse the same reader to recompute tool page items
    // and keep the set selected by the project's plugin settings.
    let mut all = super::kind(roots, home, files, effective, registry, b).items;
    all.retain(|item| setup.items.iter().any(|before| before.id == item.id));
    let turned_off = turned_off_here(files, recorded_as, b);
    // Check whether `/mcp` disabled this server for this project. Plugin servers use the name
    // `plugin:<plugin>:<server>`.
    let off_here = |item: &Item| {
        let scoped = item.plugin.as_ref().and_then(|id| {
            let plugin = registry
                .plugins
                .iter()
                .chain(&here.plugins)
                .find(|p| p.item == *id)?;
            Some(format!("plugin:{}:{}", plugin.namespace, item.name))
        });
        turned_off.contains(scoped.as_ref().unwrap_or(&item.name))
    };
    // Apply the managed-only policy and check whether the project disabled each server. Preserve
    // earlier reasons such as pending approval or denial. Resolve name conflicts below.
    for item in &mut items {
        let off_here = off_here(item);
        // Preserve any existing configuration error that prevents the server from connecting.
        if let Detail::McpServer(server) = &mut item.detail
            && server.off != Some(McpOff::UrlWithoutType)
        {
            server.off = server.off.or(if only_managed {
                Some(McpOff::ManagedOnly)
            } else {
                off_here.then_some(McpOff::DisabledHere)
            });
        }
    }
    // Resolve name conflicts again after adding project servers. A server overridden on the tool
    // page may take precedence here.
    for item in &mut all {
        let off_here = off_here(item);
        if let Detail::McpServer(server) = &mut item.detail {
            // Clear the tool page's override status before resolving conflicts again below.
            if matches!(server.off, Some(McpOff::Overridden | McpOff::Replaced)) {
                server.off = None;
            }
            if off_here && server.off.is_none() {
                server.off = Some(McpOff::DisabledHere);
            }
        }
    }
    // Resolve conflicts in a single list with setup servers first and project additions last. Then
    // use `split_off` to separate the additions, leaving the setup servers in `all`.
    let first_own = all.len();
    all.append(&mut items);
    settle(&mut all);
    let items = all.split_off(first_own);
    let off_of = |item: &Item| match &item.detail {
        Detail::McpServer(server) => server.off,
        _ => None,
    };
    // Compare stable IDs with the tool page and keep items whose status or controlling source
    // changed.
    let restated = setup
        .items
        .iter()
        .filter_map(|before| {
            all.iter()
                .find(|after| after.id == before.id)
                .map(|after| (before, after))
        })
        .filter(|(before, after)| off_of(before) != off_of(after) || before.uses() != after.uses())
        .map(|(_, after)| after.clone())
        .collect();
    let kind = Kind {
        id: KindId::Mcp,
        files: Vec::new(),
        items,
        unread,
    };
    (kind, restated)
}

/// Reads `disabledMcpServers` for this project (keyed by `recorded_as`) in the global configuration
/// file. Disabling a server in `/mcp` records it here (see "Disable a server without removing it"
/// in mcp). Plugin servers use the name `plugin:<plugin>:<server>`.
fn turned_off_here(files: &Files, recorded_as: &str, b: &Builder) -> Vec<String> {
    let record = files
        .global
        .as_ref()
        .and_then(|id| b.loaded(id)?.node()?.get("projects")?.get(recorded_as));
    record.map_or_else(Vec::new, |node| names(node, "disabledMcpServers"))
}
