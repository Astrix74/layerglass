//! Reads each MCP server in a file into an item with its transport, command, URL, environment
//! variables and headers with secrets masked, remaining fields, and files referenced by the command
//! and `headersHelper`. Managed, personal, plugin, and project servers share this format and
//! reader. See <https://code.claude.com/docs/en/mcp> and "MCP servers" in
//! <https://code.claude.com/docs/en/plugins/components>.

use std::path::Path;

use super::Origin;
use crate::format::json::{self, Json, Member, Node, Step};
use crate::fs::paths::Roots;
use crate::model::ids;
use crate::model::{
    DefinitionDiagnostic, DefinitionShape, Detail, DiagnosticReason, Group, Item, KindId, McpOff,
    McpServer, Use, UseHow, UseState, Written,
};
use crate::reading::command::{self, NoShell, Places};
use crate::reading::{Builder, Defined, JsonFile, Opened};

/// The row and the top of the detail view already show the transport, command, arguments, URL,
/// environment variables, and headers. The field list omits them.
const NOT_FIELDS: [&str; 6] = ["type", "command", "args", "url", "env", "headers"];

/// The key that holds server definitions in the global configuration file, a plugin's `.mcp.json`,
/// and the manifest.
pub(super) const WRAPPER: &str = "mcpServers";

/// Reads servers from the MCP configuration file at `path`, either under `mcpServers` or directly
/// at the top level (see "MCP servers" in plugins/components). The servers' source is `origin`.
/// Files that can't be read as JSON go in `unread`.
pub(super) fn from_file(
    roots: &Roots,
    path: &Path,
    origin: &Origin,
    unread: &mut Vec<String>,
    b: &mut Builder,
) -> Vec<Item> {
    let id = b.file(path);
    unread.extend(b.is_broken(&id).then(|| id.clone()));
    let Some(opened) = b.open(&id) else {
        return Vec::new();
    };
    let Some(read) = opened.json() else {
        return Vec::new();
    };
    match read.node.get(WRAPPER) {
        Some(map) => {
            let at = vec![Step::Name(WRAPPER.to_owned())];
            servers(roots, &read, map, &at, origin, b)
        }
        None => servers(roots, &read, read.node, &[], origin, b),
    }
}

/// Reads servers under `key` in the open file `opened`, such as `mcpServers` in the global
/// configuration file or `managedMcpServers` in managed settings. Returns an empty list if the file
/// can't be read as JSON or the key is absent.
pub(super) fn under_key(
    roots: &Roots,
    opened: &Opened,
    key: &str,
    origin: &Origin,
    b: &mut Builder,
) -> Vec<Item> {
    let Some(read) = opened.json() else {
        return Vec::new();
    };
    let Some(map) = read.node.get(key) else {
        return Vec::new();
    };
    servers(roots, &read, map, &[Step::Name(key.to_owned())], origin, b)
}

/// Creates one row per server in `map`, skipping values that aren't objects. The file containing
/// the map is `read`. The steps in `at` lead from the top of the file to the map. The source is
/// `origin`.
pub(super) fn servers(
    roots: &Roots,
    read: &JsonFile,
    map: &Node,
    at: &[Step],
    origin: &Origin,
    b: &mut Builder,
) -> Vec<Item> {
    let mut servers = Vec::new();
    let expected = DiagnosticReason::Structure {
        expected: DefinitionShape::Object,
    };
    let Some(members) = map.members() else {
        b.definition_issue(read, at, map, KindId::Mcp, expected);
        return servers;
    };
    for member in json::last_members(members) {
        if member.value.members().is_some() {
            servers.push(server(roots, read, member, at, origin, b));
        } else {
            let mut at = at.to_vec();
            at.push(Step::Name(member.name.clone()));
            b.definition_issue(read, &at, &member.value, KindId::Mcp, expected.clone());
        }
    }
    servers
}

/// Builds one server row from member `m` in the map. Includes the transport, command, URL,
/// environment variables, and headers with secrets masked, the remaining fields as written, and
/// files referenced by the command and `headersHelper`. Records the source location so the full
/// file can mark that line.
pub(super) fn server(
    roots: &Roots,
    read: &JsonFile,
    m: &Member,
    at: &[Step],
    origin: &Origin,
    b: &mut Builder,
) -> Item {
    let node = &m.value;
    let program = read.text(node.get("command"));
    let arguments: Vec<String> = match node.get("args").map(|a| &a.value) {
        Some(Json::Array(list)) => list
            .iter()
            .map(|arg| read.text(Some(arg)).unwrap_or_default())
            .collect(),
        _ => Vec::new(),
    };
    // Claude Code treats every server without a `type` as a stdio server. A `url` without a
    // `command` is therefore a configuration error. Claude Code skips the connection because it has
    // no command to run (see <https://code.claude.com/docs/en/mcp>). A server with both `url` and
    // `command` still uses stdio.
    let typed = read.text(node.get("type"));
    let off = (typed.is_none() && program.is_none() && node.get("url").is_some())
        .then_some(McpOff::UrlWithoutType)
        .or_else(|| {
            crate::tools::claude::mcp::rules::off(
                origin.effective,
                &m.name,
                node,
                origin.source,
                origin.provided,
                origin.plugin.as_ref().is_some_and(|(plugin, ..)| {
                    plugin.marketplace == crate::tools::claude::plugins::SKILLS_DIR
                }),
            )
        })
        .or_else(|| {
            (origin.provided
                && origin.effective.documents.iter().any(|document| {
                    document.file == read.file
                        && document.managed
                            == Some(
                                crate::tools::claude::settings::rules::ManagedSource::RemoteCache,
                            )
                }))
            .then_some(McpOff::NeedsConfirmation)
        });
    let transport = typed.as_deref().unwrap_or("stdio").to_owned();
    // Show the command and arguments on one line.
    let command = program.as_ref().map(|p| {
        let mut all = vec![p.clone()];
        all.extend(arguments.iter().cloned());
        all.join(" ")
    });
    let plugin = origin
        .plugin
        .as_ref()
        .map(|(_, root, data)| (*root, data.clone()));
    let places = Places {
        source: Places::project_source(origin.source, read.file, b),
        roots,
        relative_to: b.project_dir.clone(),
        variables: super::super::command_variables(b, plugin),
    };
    let mut uses = Vec::new();
    if let Some(program) = &program {
        let mut words = vec![program.clone()];
        words.extend(arguments);
        // No shell runs here. Expand only `${variable}` in the command and arguments (see
        // `command::NoShell::Variables`).
        uses = command::uses_in_exact(&words, NoShell::Variables, &places, b);
        if let Some(command) = node.get("command") {
            let script = read.written_argument(node.get("args"), 0);
            command::locate(&mut uses, &read.written(command), script.as_ref());
        }
    }
    // The command that generates headers runs through a shell (see "Use dynamic headers" in mcp).
    // Show the files it references only when the user opens them.
    if let Some(helper) = node.get("headersHelper").and_then(Node::as_str) {
        uses.extend(command::credential_uses(helper, None, &places, b));
    }
    uses.extend(policy_uses(origin, off));
    let plugin_id = origin.plugin.as_ref().map_or("", |(p, ..)| p.id.as_str());
    // Derive the ID from the plugin, the project the server is recorded under, the file, and the
    // name.
    let id = ids::id('i', &["mcp", plugin_id, origin.project, read.key, &m.name]);
    let diagnostic = transport_diagnostic(id.clone(), read, node, typed.as_deref(), &program);
    let mut path = at.to_vec();
    path.push(Step::Name(m.name.clone()));
    b.define(read.file, Defined::entry(path, id.clone(), KindId::Mcp));
    b.register_mcp_label(&id, &m.name, read.mask.name(m));
    let name = m.name.clone();
    Item {
        id,
        group: Group::Plain,
        source: origin.source,
        plugin: origin.plugin.as_ref().map(|(p, ..)| p.item.clone()),
        name,
        file: read.file.to_owned(),
        lines: Some(read.lines_of(m)),
        detail: Detail::McpServer(McpServer {
            combined: false,
            inherited_transport: None,
            inherited_arguments: None,
            diagnostic,
            transport,
            command,
            url: read.text(node.get("url")),
            env: node.get("env").map(|n| read.value(n)),
            headers: node.get("headers").map(|n| read.value(n)),
            fields: read.fields(node, &NOT_FIELDS),
            uses,
            off,
        }),
    }
}

/// Claude requires `command` for local processes and `url` for explicit remote connections.
/// Distinguishes known aliases from unknown transports.
fn transport_diagnostic(
    key: String,
    read: &JsonFile,
    node: &Node,
    typed: Option<&str>,
    program: &Option<String>,
) -> Option<DefinitionDiagnostic> {
    let command_missing = program.as_deref().is_none_or(|text| text.trim().is_empty());
    let field = match typed {
        None if node.get("type").is_some() || (command_missing && node.get("url").is_some()) => {
            "type"
        }
        None | Some("stdio") if command_missing => "command",
        Some("http" | "streamable-http" | "sse" | "ws")
            if node
                .get("url")
                .and_then(Node::as_str)
                .is_none_or(|text| text.trim().is_empty()) =>
        {
            "url"
        }
        Some(ty) if !matches!(ty, "stdio" | "http" | "streamable-http" | "sse" | "ws") => {
            let written = node.get("type").map(|value| Written {
                file: read.file.to_owned(),
                lines: read.lines_of_node(value),
            });
            let reason = DiagnosticReason::UnknownType;
            return Some(DefinitionDiagnostic::new(key, reason, written));
        }
        _ => return None,
    };
    let written = node.get(field).map(|value| Written {
        file: read.file.to_owned(),
        lines: read.lines_of_node(value),
    });
    DefinitionDiagnostic::required(key, vec![field.to_owned()], written)
}

/// Links disabled or unknown status to the list files used in the decision. Preserves each entry's
/// source after merging lists and shows fixed key names to avoid exposing original values.
fn policy_uses(origin: &Origin<'_>, off: Option<McpOff>) -> Vec<Use> {
    let keys: &[&str] = match off {
        Some(McpOff::Denied) => &["deniedMcpServers"],
        Some(McpOff::NotAllowed) => &["allowedMcpServers"],
        Some(McpOff::UnknownPolicy) => &["deniedMcpServers", "allowedMcpServers"],
        Some(McpOff::PluginOnly) => &["strictPluginOnlyCustomization"],
        _ => &[],
    };
    let mut uses: Vec<Use> = Vec::new();
    for key in keys {
        let Some(value) = origin.effective.get(&[key]) else {
            continue;
        };
        for document in
            std::iter::once(value.document).chain(value.items.iter().map(|item| item.document))
        {
            if uses
                .iter()
                .any(|used| used.file.as_deref() == Some(document.file) && used.text == *key)
            {
                continue;
            }
            uses.push(Use {
                problem: None,
                written: None,
                how: UseHow::Switch,
                text: (*key).to_owned(),
                state: UseState::Found,
                item: Some(crate::tools::claude::settings::setting_item_id(
                    document.key,
                    &[key],
                )),
                file: Some(document.file.to_owned()),
            });
        }
    }
    uses
}
