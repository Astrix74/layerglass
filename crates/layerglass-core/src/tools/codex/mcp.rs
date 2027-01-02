//! Codex MCP servers come from `[mcp_servers]` in `config.toml` (see "Configure with config.toml"
//! in <https://learn.chatgpt.com/docs/extend/mcp>) and from plugins. Portable plugins use only
//! `mcp.json`. Other plugins try a valid manifest `mcpServers` path, then `mcp.json`, then
//! `.mcp.json`.
//! `plugins.<plugin>.mcp_servers.<server>.enabled` can disable an individual plugin server (see
//! <https://learn.chatgpt.com/docs/config-file/config-reference>).
//!
//! `tools/codex/mod.rs` and `tools/codex/project.rs` both call `kind` to build the MCP tab.

/// Checks the transport structure after merging.
mod diagnostics;
/// Matches MCP names and identities against managed requirements.
mod requirements;
/// The server switch, plugin switch, and managed requirements together determine the current state.
mod switches;

use std::path::{Path, PathBuf};

use super::config::{self, Effective};
use super::plugins::{Plugin, Registry, inside};
use crate::format::json::{self, Json, Member, Node, Step};
use crate::fs::paths::{self, Roots};
use crate::model::ids;
use crate::model::{
    DefinitionShape, Detail, DiagnosticReason, Group, Item, Kind, KindId, McpOff, McpServer,
    McpTransportSource, Source,
};
use crate::reading::command::{self, NoShell, Places};
use crate::reading::{Builder, Defined, DefinitionPlace, JsonFile};

/// These fields already appear in the row and at the top of the detail view, so they are omitted
/// from the list of other fields.
const NOT_FIELDS: [&str; 5] = ["type", "command", "args", "url", "env"];
/// The key for request headers. Its value appears separately and is also omitted from the remaining
/// fields.
const HEADERS: &str = "http_headers";

/// The table of MCP servers in the configuration file.
const TABLE: &str = "mcp_servers";
/// Plugin files can nest servers under this key or declare them at the top level.
const WRAPPER: &str = "mcpServers";
/// Fallback files for non-portable plugins without a usable manifest path. The first existing file
/// wins.
const DEFAULT_FILES: [&str; 2] = ["mcp.json", ".mcp.json"];

/// Records the server's configuration layer and the plugin that supplies it.
struct Origin<'a> {
    source: Source,
    /// The plugin that supplies the servers and its directory, or `None` for servers outside
    /// plugins.
    plugin: Option<(&'a Plugin, &'a Path)>,
}

/// Builds the MCP tab for a setup or project from `[mcp_servers]` in active configuration layers
/// and server files from enabled plugins. `version` is the installed CLI version.
pub(super) fn kind(
    roots: &Roots,
    version: Option<&str>,
    effective: &Effective,
    registry: &Registry,
    b: &mut Builder,
) -> Kind {
    let mut items = Vec::new();
    let mut unread: Vec<String> = effective
        .files
        .requirement_files()
        .filter(|id| b.is_broken(id))
        .map(str::to_owned)
        .collect();
    // Treat machine configuration as managed and personal configuration as user-supplied.
    let tables = effective.files.active_files(TABLE);
    for (id, source) in tables {
        unread.extend(b.is_broken(id).then(|| id.to_owned()));
        let Some(opened) = b.open(id) else {
            continue;
        };
        let Some(read) = opened.json() else {
            continue;
        };
        if let Some(table) = read.node.get(TABLE) {
            let origin = Origin {
                source,
                plugin: None,
            };
            // The server's path within the file starts at `mcp_servers`.
            let at = [Step::Name(TABLE.to_owned())];
            items.extend(servers(roots, read, table, &at, &origin, effective, b));
        }
    }
    settle_config(roots, version, &mut items, effective, b);
    for (plugin, root) in registry.on() {
        let origin = Origin {
            source: Source::Plugin,
            plugin: Some((plugin, root)),
        };
        for path in plugin_files(plugin, root) {
            let id = b.file(&path);
            unread.extend(b.is_broken(&id).then(|| id.clone()));
            let Some(opened) = b.open(&id) else {
                continue;
            };
            let Some(read) = opened.json() else {
                continue;
            };
            // Servers can appear under `mcpServers` or directly at the top level.
            let (table, at) = match read.node.get(WRAPPER) {
                Some(map) => (map, vec![Step::Name(WRAPPER.to_owned())]),
                None => (read.node, Vec::new()),
            };
            items.extend(servers(roots, read, table, &at, &origin, effective, b));
        }
    }
    Kind {
        id: KindId::CodexMcp,
        files: Vec::new(),
        items,
        unread,
    }
}

/// Preserves the original file location of each layer's server entry. The highest layer's entry
/// shows the complete merged value. The other entries are marked as overridden.
fn settle_config(
    roots: &Roots,
    version: Option<&str>,
    items: &mut [Item],
    effective: &Effective,
    b: &mut Builder,
) {
    let Some(root) = effective.resolved() else {
        return;
    };
    let Some(table) = root.get(TABLE) else {
        return;
    };
    if table.node.members().is_none() {
        note_structure(table, &[Step::Name(TABLE.to_owned())], b);
    }
    for item in items.iter_mut() {
        if let Detail::McpServer(server) = &mut item.detail {
            server.off = Some(McpOff::Overridden);
        }
    }
    for value in &table.children {
        if value.node.members().is_none() {
            note_structure(
                value,
                &[
                    Step::Name(TABLE.to_owned()),
                    Step::Name(value.name().to_owned()),
                ],
                b,
            );
            continue;
        }
        let Some(member) = value.member else {
            // If the server table is an array, the table itself already has a structural
            // diagnostic. Array entries have no usable server names.
            continue;
        };
        let winner = ids::id('i', &["codexMcp", "", value.original.key, value.name()]);
        let origin = Origin {
            source: value.source,
            plugin: None,
        };
        if let Some(item) = items.iter_mut().find(|item| item.id == winner) {
            *item = resolved_server(
                roots,
                value,
                member,
                &[Step::Name(TABLE.to_owned())],
                &origin,
                effective,
                b,
            );
            if let Detail::McpServer(server) = &mut item.detail
                && let Some(problem) = &mut server.diagnostic
            {
                problem.blocks_configuration =
                    config::verified(version) && diagnostics::blocks_configuration(value);
            }
        }
    }
}

/// A non-object definition counts as an error only if it's still in use after merging.
fn note_structure(value: &config::Value, at: &[Step], b: &mut Builder) {
    b.definition_issue_in(
        &value.original,
        unlisted(at, value.node),
        KindId::CodexMcp,
        DiagnosticReason::Structure {
            expected: DefinitionShape::Object,
        },
        Some(super::context(b)),
    );
}

/// Returns at most one MCP server file. Portable plugins use only `mcp.json`. For other plugins,
/// prefer the manifest's `mcpServers` file if its `./` path points to an existing file inside the
/// plugin. Otherwise, use the first existing file in `DEFAULT_FILES`. Return an empty list if none
/// exists.
fn plugin_files(plugin: &Plugin, root: &Path) -> Vec<PathBuf> {
    if plugin
        .manifest
        .as_ref()
        .is_some_and(|manifest| manifest.portable)
    {
        return paths::real_file(&root.join("mcp.json"))
            .map(|_| root.join("mcp.json"))
            .into_iter()
            .collect();
    }
    let named = plugin
        .manifest
        .as_ref()
        .and_then(|manifest| manifest.settings())
        .and_then(|read| read.node.get(WRAPPER))
        .and_then(Node::as_str)
        .and_then(|written| inside(root, written));
    named
        .into_iter()
        .chain(DEFAULT_FILES.iter().map(|name| root.join(name)))
        .find(|p| paths::real_file(p).is_some())
        .into_iter()
        .collect()
}

/// Reads each server in a table. For repeated names, only the last occurrence counts. Skips values
/// that aren't tables. `at` is the table's location in the file.
fn servers(
    roots: &Roots,
    read: JsonFile,
    table: &Node,
    at: &[Step],
    origin: &Origin,
    effective: &Effective,
    b: &mut Builder,
) -> Vec<Item> {
    let read = std::rc::Rc::new(read);
    let mut out = Vec::new();
    let expected = DiagnosticReason::Structure {
        expected: DefinitionShape::Object,
    };
    let Some(members) = table.members() else {
        if origin.plugin.is_some() {
            b.definition_issue_in(
                &read,
                unlisted(at, table),
                KindId::CodexMcp,
                expected,
                Some(super::context(b)),
            );
        }
        return out;
    };
    for member in json::last_members(members) {
        if member.value.members().is_some() {
            let mut value = config::Value::read(&read, &member.value, origin.source);
            value.member = Some(member);
            out.push(resolved_server(
                roots, &value, member, at, origin, effective, b,
            ));
        } else if origin.plugin.is_some() {
            let mut path = at.to_vec();
            path.push(Step::Name(member.name.clone()));
            b.definition_issue_in(
                &read,
                unlisted(&path, &member.value),
                KindId::CodexMcp,
                expected.clone(),
                Some(super::context(b)),
            );
        }
    }
    out
}

/// Returns the `command` or `url` that determines the connection. Leaves conflicts between
/// transports from different files to the existing diagnostic that identifies both sources.
fn transport<'v, 'a>(node: &'v config::Value<'a>) -> Option<&'v config::Value<'a>> {
    match (node.get("command"), node.get("url")) {
        (Some(field), None) | (None, Some(field)) => Some(field),
        (Some(command), Some(url)) if command.original.key == url.original.key => Some(command),
        _ => None,
    }
}

/// When a different file supplies a connection field, links to the server of the same name in that
/// file.
fn inherited(
    field: &config::Value,
    node: &config::Value,
    plugin: &str,
    name: &str,
) -> Option<McpTransportSource> {
    (field.original.key != node.original.key).then(|| McpTransportSource {
        source: field.source,
        file: field.original.file.to_owned(),
        item: ids::id('i', &["codexMcp", plugin, field.original.key, name]),
    })
}

/// Builds server details from configuration values that retain all their sources. Commands,
/// environment variables, and request headers each use their original node for masking.
fn resolved_server(
    roots: &Roots,
    node: &config::Value,
    m: &Member,
    at: &[Step],
    origin: &Origin,
    effective: &Effective,
    b: &mut Builder,
) -> Item {
    let read = &node.original;
    let program = node.get("command").and_then(config::Value::text);
    // Take the strings in `args`. Treat a non-list as absent.
    let written_arguments = node
        .get("args")
        .filter(|value| matches!(value.node.value, Json::Array(_)));
    let arguments: Vec<String> = written_arguments
        .map(|value| {
            value
                .children
                .iter()
                .map(|argument| argument.text().unwrap_or_default())
                .collect()
        })
        .unwrap_or_default();
    // Use `type` as written if present. Otherwise, follow the documentation. A `command` indicates
    // a STDIO server, and a `url` indicates a Streamable HTTP server (see "STDIO servers" and
    // "Streamable HTTP servers" in <https://learn.chatgpt.com/docs/extend/mcp>). If neither is
    // present, leave the unknown type blank.
    let connects_by = node
        .get("type")
        .and_then(config::Value::text)
        .unwrap_or_else(|| {
            if program.is_some() {
                "stdio".to_owned()
            } else if node.get("url").is_some() {
                "http".to_owned()
            } else {
                String::new()
            }
        });
    // Display the program and arguments together on one line.
    let command = program.as_ref().map(|p| {
        let mut all = vec![p.clone()];
        all.extend(arguments.iter().cloned());
        all.join(" ")
    });
    // MCP arguments in portable plugins use their own two placeholders. The compatibility variables
    // for hooks don't apply to MCP. See
    // <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/codex-mcp/src/agent_plugin_config.rs#L201-L219>.
    let mut variables = vec![
        ("HOME", Some(roots.home.clone())),
        (super::HOME_VARIABLE, Some(b.config_dir.clone())),
    ];
    if let Some((plugin, root)) = origin.plugin
        && plugin.manifest.as_ref().is_some_and(|m| m.portable)
    {
        variables.push(("PLUGIN_ROOT", Some(root.to_owned())));
        variables.push(("PLUGIN_DATA", plugin.data_dir(&b.config_dir)));
    }
    let places = Places {
        // After merging, the program, arguments, and working directory can come from different
        // layers. Paths supplied by a project must never inherit permissions from a user command.
        source: ["args", "cwd", "command", "http_headers_helper"]
            .into_iter()
            .filter_map(|key| node.get(key))
            .find_map(|v| Places::project_source(v.source, v.original.file, b)),
        roots,
        relative_to: match node.get("cwd") {
            None => b.project_dir.clone(),
            Some(cwd) => cwd
                .text()
                .filter(|text| !text.contains('$') && !text.contains(crate::redact::MASK))
                .map(PathBuf::from)
                .filter(|path| path.is_absolute() && !paths::has_parent_component(path)),
        },
        variables,
    };
    let mut uses = Vec::new();
    // The program and arguments bypass the shell. Expand only the tool's own placeholders.
    if let Some(program) = &program {
        let mut words = vec![program.clone()];
        words.extend(arguments);
        uses = command::uses_in_exact(
            &words,
            NoShell::Placeholders(&["PLUGIN_ROOT", "PLUGIN_DATA"]),
            &places,
            b,
        );
        if let Some(at) = node.get("command").map(diagnostics::written) {
            let script = node
                .get("args")
                .and_then(|value| value.children.first())
                .map(diagnostics::written);
            command::locate(&mut uses, &at, script.as_ref());
        }
    }
    // `http_headers_helper` runs on this Mac and prints request headers (see
    // <https://learn.chatgpt.com/docs/extend/mcp>). Treat files it references as credentials and
    // open them only when the user clicks.
    if let Some(helper) = node
        .get("http_headers_helper")
        .and_then(config::Value::as_str)
    {
        uses.extend(command::credential_uses(helper, None, &places, b));
    }
    // Derive the ID from the plugin, file, and server name.
    let plugin_id = origin.plugin.map_or("", |(p, _)| p.id.as_str());
    let id = ids::id('i', &["codexMcp", plugin_id, read.key, &m.name]);
    let diagnostic = diagnostics::transport(id.clone(), node);
    // Record the server's location so the full file view can label it on the right line.
    let mut path = at.to_vec();
    path.push(Step::Name(m.name.clone()));
    b.define(
        read.file,
        Defined::entry(path, id.clone(), KindId::CodexMcp),
    );
    let off = switches::read(
        effective,
        origin.plugin.map(|(plugin, _)| plugin.id.as_str()),
        node,
        &mut uses,
    );
    let mut not_fields = NOT_FIELDS.to_vec();
    not_fields.push(HEADERS);
    b.register_mcp_label(&id, &m.name, read.mask.name(m));
    let name = m.name.clone();
    Item {
        id,
        group: Group::Plain,
        source: origin.source,
        plugin: origin.plugin.map(|(p, _)| p.item.clone()),
        name,
        file: read.file.to_owned(),
        lines: Some(read.lines_of(m)),
        detail: Detail::McpServer(McpServer {
            combined: node.is_combined(),
            inherited_transport: transport(node)
                .and_then(|field| inherited(field, node, plugin_id, &m.name)),
            // Arguments appear only alongside the program.
            inherited_arguments: transport(node)
                .and(program.as_ref())
                .and(written_arguments)
                .and_then(|field| inherited(field, node, plugin_id, &m.name)),
            diagnostic,
            transport: connects_by,
            command,
            url: node.get("url").and_then(config::Value::text),
            env: node.get("env").map(config::Value::display),
            headers: node.get(HEADERS).map(config::Value::display),
            fields: node.fields(&not_fields),
            uses,
            off,
        }),
    }
}

/// For a definition that can't produce an item, attaches the issue to the file.
fn unlisted<'a>(path: &'a [Step], node: &'a Node) -> DefinitionPlace<'a> {
    DefinitionPlace {
        path,
        node,
        item: None,
    }
}
