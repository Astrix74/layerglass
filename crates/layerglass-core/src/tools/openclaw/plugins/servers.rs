//! Bundles that follow the Agent Plugins standard use `mcp.json`. Other MCP sources include
//! `.mcp.json`, files listed in the manifest and inline `mcpServers`. Only Claude Code bundles
//! supply language servers, from `.lsp.json` and files listed in the manifest. Definitions with the
//! same name merge field by field, with later values taking precedence. MCP servers in the main
//! configuration override plugin servers of the same name.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/plugins/bundle-mcp.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/plugins/bundle-lsp.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/bundle-mcp-config.ts>
/// Agent Plugins requirements for `mcp.json`.
mod standard;

use super::contents::Source;
use super::{Format, Plugin, Verdict};
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{
    At, Discovery, Fact,
    json::{Document, pointer},
};
use crate::tools::openclaw::includes::Config;
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// The manifest key for MCP servers. Standalone files may also use it as a wrapper.
const SERVERS: &str = "mcpServers";

/// The native manifest key that specifies the path to the setting that enables a server.
const SWITCH: &str = "enabledByConfig";

/// A server definition at one location.
struct Found {
    /// The index of the plugin that owns the server.
    plugin: usize,
    file: usize,
    location: At,
    node: Value,
    /// The result when this definition is unusable and excluded from merging.
    closed: Option<Verdict>,
}

/// Servers grouped by name in OpenClaw merge order.
type Groups = BTreeMap<String, Vec<Found>>;

/// Registers servers from all plugins. `sources` lists registered files in plugin order.
pub(in super::super) fn apply(
    scan: &mut Discovery<'_>,
    plugins: &[Plugin],
    sources: &[Source],
    config: &Config,
) {
    let mut mcp = Groups::new();
    let mut language = Groups::new();
    for (n, plugin) in plugins.iter().enumerate() {
        for source in sources.iter().filter(|source| source.plugin == n) {
            let Some(doc) = open(scan, source.file) else {
                continue;
            };
            let mut reader = Reader {
                scan: &mut *scan,
                n,
                plugin,
                config,
                kind: source.kind,
            };
            if source.kind == Category::LanguageServers {
                reader.read(source.file, &doc, "", &["lspServers"], &mut language);
            } else if plugin.format != Format::Agent {
                reader.read(source.file, &doc, "", &[SERVERS, "servers"], &mut mcp);
            } else if standard::document(&doc.data) {
                reader.read(source.file, &doc, "", &[SERVERS], &mut mcp);
            } else {
                // The entire file violates the standard. Other plugin contents remain usable.
                reader.wrong(source.file, SERVERS, At::File);
            }
        }
        // Process servers defined directly in the manifest after those in files.
        if let Some((file, doc)) = &plugin.manifest
            && plugin.format != Format::Agent
            && plugin.field(SERVERS).is_some_and(Value::is_object)
        {
            let nested: &[&str] = match plugin.format {
                Format::Native => &[],
                _ => &[SERVERS, "servers"],
            };
            let mut reader = Reader {
                scan: &mut *scan,
                n,
                plugin,
                config,
                kind: Category::Mcp,
            };
            reader.read(*file, doc, &pointer(&[SERVERS]), nested, &mut mcp);
        }
    }
    let configured = config.root.at(&["mcp", "servers"]);
    for (kind, groups) in [(Category::Mcp, mcp), (Category::LanguageServers, language)] {
        for (name, mut group) in groups {
            if kind == Category::Mcp {
                for parts in group.chunk_by_mut(|a, b| a.plugin == b.plugin) {
                    if plugins[parts[0].plugin].format != Format::Native {
                        bundle_switch(parts);
                    }
                }
            }
            let own = configured.filter(|_| kind == Category::Mcp);
            let own = own.and_then(|servers| servers.get(&name));
            let above = own.map(|server| server.place.file);
            settle(scan, plugins, kind, &name, &group, above);
        }
    }
}

/// Reads a server file. If the file is unreadable, its record already explains why.
fn open(scan: &mut Discovery<'_>, file: usize) -> Option<Document> {
    if scan.catalog.files[file].problem.is_some() {
        scan.incomplete_source(file);
        return None;
    }
    let doc = scan.json(file);
    if doc.is_none() {
        scan.reject_malformed(file);
    }
    doc
}

/// Extracts servers from a plugin's files.
struct Reader<'a, 's> {
    scan: &'a mut Discovery<'s>,
    /// The plugin index.
    n: usize,
    plugin: &'a Plugin,
    /// The main configuration. Plugin settings can enable servers in native plugins.
    config: &'a Config,
    kind: Category,
}

impl Reader<'_, '_> {
    /// Reads servers at `at`. Uses the first optional wrapper found in `nested`. If none is
    /// present, treats each key as a server.
    fn read(
        &mut self,
        file: usize,
        doc: &Document,
        at: &str,
        nested: &[&str],
        groups: &mut Groups,
    ) {
        let start = doc.data.pointer(at);
        let inner = nested.iter().find(|key| {
            start
                .and_then(|start| start.get(**key))
                .is_some_and(Value::is_object)
        });
        let at = inner.map_or_else(|| at.to_owned(), |key| format!("{at}{}", pointer(&[key])));
        let Some(entries) = doc.data.pointer(&at).and_then(Value::as_object) else {
            return;
        };
        for (name, node) in entries {
            let location = doc.at_pointer(&format!("{at}{}", pointer(&[name])));
            let standard = self.plugin.format == Format::Agent;
            if !node.is_object() || standard && !standard::server(node, &self.plugin.folder) {
                // Without a wrapper, sibling keys such as `$schema` aren't servers.
                if inner.is_some() || nested.is_empty() {
                    self.wrong(file, name, location);
                }
                continue;
            }
            let found = Found {
                plugin: self.n,
                file,
                location,
                node: node.clone(),
                closed: self.plugin.closed.or_else(|| self.switched_off(node)),
            };
            groups.entry(name.clone()).or_default().push(found);
        }
    }

    /// Checks whether the server is explicitly disabled or the plugin setting that enables it is
    /// off.
    fn switched_off(&self, node: &Value) -> Option<Verdict> {
        if self.kind != Category::Mcp || self.plugin.format != Format::Native {
            return None;
        }
        if let Some(path) = node.get(SWITCH) {
            let keys: Option<Vec<&str>> = path
                .as_array()
                .map(|keys| keys.iter().map(|key| key.as_str().unwrap_or("")).collect());
            let on = keys.filter(|keys| !keys.is_empty()).and_then(|keys| {
                let own = ["plugins", "entries", &self.plugin.id, "config"];
                self.config.root.at(&own)?.at(&keys)?.switch()
            });
            return (on != Some(true)).then_some((
                State::Disabled,
                Reason::SwitchedOff,
                self.config.file,
            ));
        }
        let off = node.get("enabled") == Some(&Value::Bool(false));
        off.then_some((State::Disabled, Reason::DeclaredHere, None))
    }

    /// Registers an invalid definition.
    fn wrong(&mut self, file: usize, name: &str, location: At) {
        let (state, reason) = (State::Invalid, Reason::InvalidDeclaration);
        let fact = Fact::new(self.kind, name, state, reason, location);
        self.scan.record(file, fact);
    }
}

/// Applies a bundle's files before its manifest. Only servers still disabled after that merge are
/// excluded from merging across plugins.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/plugins/bundle-mcp.ts#L453-L481>
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/plugins/bundle-mcp.ts#L587-L593>
fn bundle_switch(parts: &mut [Found]) {
    let Some(last) = parts
        .iter()
        .rev()
        .find(|part| part.node.get("enabled").is_some())
    else {
        return;
    };
    if last.node["enabled"] != false {
        return;
    }
    let source = last.file;
    for part in parts.iter_mut().filter(|part| part.closed.is_none()) {
        part.closed = Some(if part.file == source {
            (State::Disabled, Reason::DeclaredHere, None)
        } else {
            (State::Disabled, Reason::SwitchedOff, Some(source))
        });
    }
}

/// Registers one row per definition of the same server name. `above` is the file in the main
/// configuration that defines a server of that name.
fn settle(
    scan: &mut Discovery<'_>,
    plugins: &[Plugin],
    kind: Category,
    name: &str,
    group: &[Found],
    above: Option<usize>,
) {
    for (n, found) in group.iter().enumerate() {
        // Plugins in other workspaces are unrelated.
        let own = plugins[found.plugin].workspace;
        let visible = |other: &Found| {
            let workspace = plugins[other.plugin].workspace;
            other.closed.is_none() && (workspace.is_none() || workspace == own)
        };
        let mut node = Value::Object(Map::new());
        let mut other = None;
        for (i, part) in group.iter().enumerate() {
            if found.closed.is_some() || !visible(part) {
                continue;
            }
            merge(&mut node, &part.node);
            // Prefer a link to a later definition because its fields override this one. Don't link
            // a file to itself if two paths lead to it.
            let apart = i != n && !scan.same_file(part.file, found.file);
            if apart && other.is_none_or(|last| last < n || i > n) {
                other = Some(i);
            }
        }
        let used = if found.closed.is_some() {
            &found.node
        } else {
            &node
        };
        let (mut state, mut reason) = connection(kind, used);
        let mut related = None;
        if let Some(closed) = found.closed {
            (state, reason, related) = closed;
        } else if above.is_some() {
            (state, reason, related) = (State::Overridden, Reason::HigherPriority, above);
        } else if let Some(other) = other
            && state == State::Selected
        {
            (reason, related) = (Reason::Merged, Some(group[other].file));
        }
        let mut fact = Fact::new(kind, name, state, reason, found.location.clone());
        let related = related.filter(|&file| file != found.file);
        fact.related = related.map(|file| file as u32);
        scan.record(found.file, fact);
    }
}

/// Merges later content into the base. Merges objects field by field, deletes fields set to null,
/// and replaces other values with later ones.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/merge-patch.ts>
fn merge(base: &mut Value, over: &Value) {
    let Value::Object(more) = over else {
        *base = over.clone();
        return;
    };
    if !base.is_object() {
        *base = Value::Object(Map::new());
    }
    let Value::Object(members) = base else {
        return;
    };
    for (key, value) in more {
        if value.is_null() {
            members.remove(key);
        } else {
            merge(members.entry(key.clone()).or_insert(Value::Null), value);
        }
    }
}

/// Checks the server's connection settings. A command always takes precedence when present.
/// Language servers support only commands.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/mcp-transport-config.ts>
fn connection(kind: Category, node: &Value) -> (State, Reason) {
    let text = |key: &str| {
        let text = node.get(key).and_then(Value::as_str).map(str::trim);
        text.filter(|text| !text.is_empty())
    };
    if text("command").is_some() {
        return (State::Selected, Reason::DeclaredHere);
    }
    let Some(url) = text("url").filter(|_| kind == Category::Mcp) else {
        return (State::Invalid, Reason::MissingConnection);
    };
    let written = text("transport").or_else(|| text("type"));
    let known = written.is_none_or(|kind| {
        ["http", "sse", "streamable-http"].contains(&kind.to_lowercase().as_str())
    });
    if known && web(url) {
        (State::Selected, Reason::DeclaredHere)
    } else {
        (State::Invalid, Reason::InvalidDeclaration)
    }
}

/// Checks whether the URL is usable for connections. Rejects URLs containing a username or
/// password.
fn web(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    ["http", "https"].contains(&scheme.to_lowercase().as_str())
        && !host.is_empty()
        && !host.contains('@')
}
