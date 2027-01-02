//! Registers a plugin's skill, command, and subagent files and records where it declares hooks and
//! MCP servers. The manifest can specify locations for each kind. If it sets `skills`, only the
//! listed directories apply. For commands, subagents, hooks, and servers, ZCode checks the
//! specified locations after the defaults.
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/plugins/plugin-components.ts>
//! and
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/plugins/hook-sources.ts>
use super::super::extensions::Extensions;
use super::super::{
    header,
    names::{command_name, description},
};
use super::{Plugins, manifest};
use crate::fs::paths;
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{At, Discovery, Fact, declarations::described, json::pointer};
use serde_json::Value;
use std::path::PathBuf;

const HOOKS: &str = "hooks/hooks.json";

const SERVERS: &str = ".mcp.json";

/// Where a hook or server is declared.
pub(in super::super) enum Written {
    File(usize),
    /// A JSON Pointer to a location in the manifest.
    Inline(String),
}

/// A command declared directly in the manifest. When ZCode loads the plugin, it saves the command
/// to a file before using it.
pub(in super::super) struct Command {
    /// The parent plugin's position in [`Plugins::list`].
    pub plugin: usize,
    /// The name as written, even when invalid.
    pub name: String,
    /// The source's position in the registration order shared with command directories. Lower
    /// numbers take precedence.
    pub root: usize,
    /// Whether the syntax and description are valid. Unknown if the source file can't be read.
    pub valid: Option<bool>,
    pub description: Option<String>,
    pub at: At,
}

impl Plugins {
    /// Registers the contents of plugin `n`.
    pub(super) fn contents(
        &mut self,
        scan: &mut Discovery<'_>,
        n: usize,
        extensions: &mut Extensions,
    ) {
        let plugin = &self.list[n];
        let data = &plugin.manifest.data;
        let scope = scan.catalog.files[plugin.file].scope;
        let first = scan.catalog.files.len();
        scan.layer(scope, plugin.folder.clone());

        let mut places = Places::new(plugin);
        let default = data.get("skills").is_none().then_some("skills");
        for dir in places.folders(default, "skills", Category::Skills) {
            extensions.plugin_skills(scan, n, &dir);
        }
        for dir in places.folders(Some("commands"), "commands", Category::Commands) {
            extensions.plugin_commands(scan, n, &dir);
        }
        for dir in places.folders(Some("agents"), "agents", Category::Agents) {
            extensions.plugin_agents(scan, n, &dir);
        }
        let hooks = places.files(scan, HOOKS, "hooks", Category::Hooks);
        let servers = places.files(scan, SERVERS, "mcpServers", Category::Mcp);
        for (kind, key, at) in places.outside {
            let location = manifest::location(&plugin.manifest, &at);
            let reason = Reason::InvalidDeclaration;
            scan.record(
                plugin.file,
                Fact::new(kind, key, State::Invalid, reason, location),
            );
        }
        self.commands.extend(written(scan, plugin, n, extensions));
        scan.declared_by(first, plugin.file);
        let data = scan.catalog.files[plugin.file].plugin_data.clone();
        for child in &mut scan.catalog.files[first..] {
            child.plugin_root = Some(plugin.folder.clone());
            child.plugin_data.clone_from(&data);
        }
        let plugin = &mut self.list[n];
        plugin.hooks = hooks;
        plugin.servers = servers;
    }
}

/// Resolves paths in the manifest and records those that leave the plugin directory.
struct Places<'a> {
    plugin: &'a super::Plugin,
    /// Invalid fields and their categories.
    outside: Vec<(Category, &'static str, String)>,
}

impl<'a> Places<'a> {
    /// Starts with a plugin manifest and no known errors.
    fn new(plugin: &'a super::Plugin) -> Self {
        Self {
            plugin,
            outside: Vec::new(),
        }
    }

    /// Makes a path relative to the plugin directory and records it if it leaves that directory.
    fn inside(
        &mut self,
        text: &str,
        key: &'static str,
        kind: Category,
        at: &str,
    ) -> Option<String> {
        let local = manifest::inside(text, &self.plugin.folder);
        if local.is_none() {
            self.outside.push((kind, key, at.to_owned()));
        }
        local.map(|local| local.to_string_lossy().into_owned())
    }

    /// Returns all directories for one kind of content, with the default first and duplicates
    /// removed.
    fn folders(&mut self, default: Option<&str>, key: &'static str, kind: Category) -> Vec<String> {
        let mut found: Vec<String> = default.map(str::to_owned).into_iter().collect();
        for (at, text) in manifest::listed(&self.plugin.manifest.data, key) {
            if let Some(dir) = self.inside(text, key, kind, &at)
                && !found.contains(&dir)
            {
                found.push(dir);
            }
        }
        found
    }

    /// Returns all hook or server sources, with the default file first. Reads each file once and
    /// skips missing files.
    fn files(
        &mut self,
        scan: &mut Discovery<'_>,
        default: &str,
        key: &'static str,
        kind: Category,
    ) -> Vec<Written> {
        let mut found = Vec::new();
        let mut opened: Vec<PathBuf> = Vec::new();
        let mut open = |scan: &mut Discovery<'_>, local: &str| {
            let real = paths::real_file(&scan.root.join(local))?;
            if opened.contains(&real) {
                return None;
            }
            let file = scan.register_file_index(local, kind)?;
            opened.push(real);
            Some(Written::File(file))
        };
        found.extend(open(scan, default));
        let mut todo: Vec<(String, &Value)> = Vec::new();
        if let Some(value) = self.plugin.manifest.data.get(key) {
            todo.push((pointer(&[key]), value));
        }
        while let Some((at, value)) = todo.pop() {
            match value {
                Value::Array(items) => {
                    let items = items.iter().enumerate().rev();
                    todo.extend(items.map(|(i, item)| (format!("{at}/{i}"), item)));
                }
                Value::String(text) => {
                    if let Some(local) = self.inside(text, key, kind, &at) {
                        found.extend(open(scan, &local));
                    }
                }
                _ => found.push(Written::Inline(at)),
            }
        }
        found
    }
}

/// When the manifest's `commands` is an object, each key names a command. Its `content` holds the
/// body or its `source` points to a file in the plugin.
fn written(
    scan: &mut Discovery<'_>,
    plugin: &super::Plugin,
    n: usize,
    extensions: &mut Extensions,
) -> Vec<Command> {
    let Some(entries) = plugin
        .manifest
        .data
        .get("commands")
        .and_then(Value::as_object)
    else {
        return Vec::new();
    };
    let root = extensions.reserve();
    let read = |(key, entry): (&String, &Value)| {
        let name = key.trim().trim_start_matches('/').to_lowercase();
        let text = |key: &str| {
            let text = entry.get(key).and_then(Value::as_str);
            text.filter(|text| !text.is_empty())
        };
        let mut summary = text("description").and_then(described);
        let check =
            |markdown: &str| description(&header::split(markdown, false), Category::Commands);
        let valid = match (text("source"), text("content")) {
            _ if !command_name(&name) => Some(false),
            (Some(source), None) => match manifest::inside(source, &plugin.folder) {
                Some(local) => {
                    let path = plugin.folder.join(local);
                    scan.watch_dynamic(
                        &path,
                        &plugin.folder,
                        crate::sources::references::Watch::File,
                    );
                    if paths::missing(&path) {
                        Some(false)
                    } else {
                        source_text(&path, &plugin.folder).map(|body| {
                            if summary.is_none() {
                                summary = check(&body);
                            }
                            summary.is_some()
                        })
                    }
                }
                None => Some(false),
            },
            (None, Some(content)) => {
                summary = summary.or_else(|| check(content));
                Some(summary.is_some())
            }
            _ => Some(false),
        };
        Command {
            plugin: n,
            name: if valid != Some(false) {
                name
            } else {
                key.clone()
            },
            root,
            valid,
            description: summary,
            at: manifest::location(&plugin.manifest, &pointer(&["commands", key])),
        }
    };
    entries.iter().map(read).collect()
}

/// Reads command bodies only from regular files inside the plugin directory. Checks both the
/// original and resolved paths to avoid private data.
fn source_text(path: &std::path::Path, folder: &std::path::Path) -> Option<String> {
    let root = paths::real_dir(folder)?;
    let real = paths::real_file(path)?;
    if crate::sources::private(path)
        || crate::sources::private(&real)
        || crate::sources::single_link(&crate::sources::text::stamp(path)?).is_err()
    {
        return None;
    }
    let read = crate::sources::text::read_member(path, &root)?;
    (read.state == crate::model::FileState::Text).then_some(read.text)
}
