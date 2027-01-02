//! Code intelligence comes from language servers supplied exclusively by plugins (see
//! plugins/code-intelligence). Plugins can define servers in `.lsp.json` in the plugin directory or
//! in `lspServers` in the manifest or marketplace entry. The latter replaces servers with the same
//! name (see plugins/manifest-reference, `lspServers`). As observed on 2026-11-04, official plugins
//! define servers in marketplace entries and have no `.lsp.json`.
//!
//! The `setup` function in `tools/claude/mod.rs` calls `kind` for enabled plugins. When reading a
//! project, `project/kinds.rs` calls `in_project` for plugins enabled only in that project.
//!
//! See <https://code.claude.com/docs/en/plugins/code-intelligence> and
//! <https://code.claude.com/docs/en/plugins/manifest-reference> (`lspServers`).

use std::path::Path;

use super::plugins::{Part, Plugin, Registry};
use crate::format::json::{self, Member, Node, Step};
use crate::fs::paths;
use crate::model::ids;
use crate::model::{
    DefinitionShape, Detail, DiagnosticReason, Group, Item, Kind, KindId, LanguageServer,
    ServedLanguage, Source,
};
use crate::reading::command::{self, Places};
use crate::reading::{Builder, Defined, JsonFile, Opened};

/// The row and the top of the detail view already show the command, arguments, and language for
/// each extension. The field list omits them.
const NOT_FIELDS: [&str; 3] = ["command", "args", "extensionToLanguage"];

/// The code intelligence kind lists language servers from enabled plugins in `registry`.
pub(crate) fn kind(registry: &Registry, b: &mut Builder) -> Kind {
    let mut files = Vec::new();
    let mut found: Vec<(Item, Defined)> = Vec::new();
    for (plugin, root) in registry.on() {
        for server in plugin_servers(plugin, root, &mut files, b) {
            // Later declarations replace servers with the same name. The ID comes from the plugin
            // and server name, so matching names within a plugin yield matching IDs.
            found.retain(|(item, _)| item.id != server.0.id);
            found.push(server);
        }
    }
    // Record source locations only for the surviving entries. The replaced declaration shares its
    // replacement's ID, so annotating it would link to a different definition.
    let mut items = Vec::new();
    for (item, defined) in found {
        b.define(&item.file, defined);
        items.push(item);
    }
    Kind {
        id: KindId::CodeIntelligence,
        unread: files.iter().filter(|id| b.is_broken(id)).cloned().collect(),
        files,
        items,
    }
}

/// Lists language servers for the project page from plugins enabled only in this project (`here`).
pub(crate) fn in_project(here: &Registry, b: &mut Builder) -> Kind {
    kind(here, b)
}

/// Lists language servers supplied by `plugin` in `root`. Load order starts with `.lsp.json`,
/// followed by the manifest and marketplace entry. Each server includes its source location so the
/// caller can decide which declarations to mark in the full file.
fn plugin_servers(
    plugin: &Plugin,
    root: &Path,
    files: &mut Vec<String>,
    b: &mut Builder,
) -> Vec<(Item, Defined)> {
    let mut out = Vec::new();
    let default = root.join(".lsp.json");
    if paths::real_file(&default).is_some() {
        out.extend(from_file(plugin, &default, files, b));
    }
    for declared in plugin.declared() {
        for part in declared.parts("lspServers", root) {
            match part {
                // Points to another file.
                Part::Path(path) => out.extend(from_file(plugin, &path, files, b)),
                // Defined directly in the manifest or marketplace entry.
                Part::Inline(node, at) => {
                    if let Some(read) = declared.opened.json() {
                        out.extend(from_map(plugin, &read, node, &at, b));
                    }
                }
            }
        }
    }
    out
}

/// Reads servers from the language server configuration file at `path`. The top level maps names to
/// configurations. Returns an empty list if the file is missing or can't be read as JSON.
fn from_file(
    plugin: &Plugin,
    path: &Path,
    files: &mut Vec<String>,
    b: &mut Builder,
) -> Vec<(Item, Defined)> {
    let id = b.file(path);
    if !files.contains(&id) {
        files.push(id.clone());
    }
    let opened: Option<Opened> = b.open(&id);
    opened
        .as_ref()
        .and_then(Opened::json)
        .map(|read| from_map(plugin, &read, read.node, &[], b))
        .unwrap_or_default()
}

/// Produces one row per server in `map`. The file containing the map is `read`. The steps in `at`
/// lead from the top of the file to the map so the full file can show annotations.
fn from_map(
    plugin: &Plugin,
    read: &JsonFile,
    map: &Node,
    at: &[Step],
    b: &mut Builder,
) -> Vec<(Item, Defined)> {
    let expected = DiagnosticReason::Structure {
        expected: DefinitionShape::Object,
    };
    let Some(members) = map.members() else {
        b.definition_issue(read, at, map, KindId::CodeIntelligence, expected);
        return Vec::new();
    };
    let mut found = Vec::new();
    for m in json::last_members(members) {
        let mut path = at.to_vec();
        path.push(Step::Name(m.name.clone()));
        if m.value.members().is_none() {
            b.definition_issue(
                read,
                &path,
                &m.value,
                KindId::CodeIntelligence,
                expected.clone(),
            );
            continue;
        }
        let mut fields = Vec::new();
        if !valid_languages(&m.value) {
            fields.push("extensionToLanguage".to_owned());
        }
        if m.value
            .get("command")
            .and_then(Node::as_str)
            .is_none_or(|s| s.trim().is_empty())
        {
            fields.push("command".to_owned());
        }
        if !fields.is_empty() {
            b.definition_issue(
                read,
                &path,
                &m.value,
                KindId::CodeIntelligence,
                DiagnosticReason::RequiredFields { fields },
            );
        }
        found.push(server(plugin, read, m, at, b));
    }
    found
}

/// Language servers must declare a nonempty mapping from extensions to languages. Keeps other
/// readable fields to help locate errors.
fn valid_languages(node: &Node) -> bool {
    node.get("extensionToLanguage")
        .and_then(Node::members)
        .is_some_and(|members| {
            !members.is_empty()
                && json::last_members(members).iter().all(|m| {
                    m.name.strip_prefix('.').is_some_and(|suffix| {
                        !suffix.trim().is_empty() && !suffix.contains(char::is_whitespace)
                    }) && m.value.as_str().is_some_and(|s| !s.trim().is_empty())
                })
        })
}

/// Builds one language server row with the name, launch command and arguments, supported extensions
/// and languages, and remaining fields as written. The member `m` represents the server in the map.
/// Returns its source location too so the full file can mark that line.
fn server(
    plugin: &Plugin,
    read: &JsonFile,
    m: &Member,
    at: &[Step],
    b: &mut Builder,
) -> (Item, Defined) {
    // Join the command and arguments on one line with secrets masked in both.
    let mut words = vec![read.text(m.value.get("command")).unwrap_or_default()];
    if let Some(args) = m.value.get("args").and_then(|a| match &a.value {
        json::Json::Array(items) => Some(items),
        _ => None,
    }) {
        for arg in args {
            words.push(read.text(Some(arg)).unwrap_or_default());
        }
    }
    let command = words.join(" ");
    let dirs = plugin
        .root
        .as_deref()
        .map(|root| (root, plugin.data_dir(&b.config_dir)));
    let places = Places {
        source: None,
        roots: b.roots(),
        relative_to: b.project_dir.clone(),
        variables: super::command_variables(b, dirs),
    };
    let mut uses = command::uses_in_exact(&words, super::PATHS, &places, b);
    if let Some(value) = m.value.get("command") {
        let script = read.written_argument(m.value.get("args"), 0);
        command::locate(&mut uses, &read.written(value), script.as_ref());
    }
    // The `extensionToLanguage` map gives the language for each extension.
    let languages = m
        .value
        .get("extensionToLanguage")
        .and_then(Node::members)
        .map(json::last_members)
        .unwrap_or_default()
        .into_iter()
        .map(|l| ServedLanguage {
            extension: read.mask.name(l),
            language: read.text(Some(&l.value)).unwrap_or_default(),
        })
        .collect();
    let id = ids::id('i', &["languageServer", &plugin.id, &m.name]);
    // Append the server name to the map's path to locate the server in the file.
    let mut path = at.to_vec();
    path.push(Step::Name(m.name.clone()));
    let defined = Defined::entry(path, id.clone(), KindId::CodeIntelligence);
    let item = Item {
        id,
        group: Group::Plain,
        source: Source::Plugin,
        plugin: Some(plugin.item.clone()),
        name: read.mask.name(m),
        file: read.file.to_owned(),
        lines: Some(read.lines_of(m)),
        detail: Detail::LanguageServer(LanguageServer {
            command,
            uses,
            languages,
            fields: read.fields(&m.value, &NOT_FIELDS),
        }),
    };
    (item, defined)
}
