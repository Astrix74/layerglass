//! Registers plugin skills, commands, and hooks and records which files define servers. Native
//! plugins use only directories listed in the manifest. Bundles have default directories and can
//! specify others in the manifest. Explicit paths must stay inside the plugin directory.
//! <https://docs.openclaw.ai/plugins/bundles>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/plugins/bundle-manifest.ts>
use super::{Format, Plugin};
use crate::fs::paths;
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{Discovery, Fact, TreeRules, json::pointer};
use crate::tools::openclaw::commands::Commands;
use crate::tools::openclaw::hooks::Hooks;
use crate::tools::openclaw::skills::Skills;
use serde_json::Value;
use std::path::PathBuf;

/// Lists that receive plugin contents for later comparison with other sources.
pub(in super::super) struct Lists<'a> {
    pub skills: &'a mut Skills,
    pub commands: &'a mut Commands,
    pub hooks: &'a mut Hooks,
}

/// Registers the contents of all plugins and returns the files that define servers.
pub(in super::super) fn collect(
    scan: &mut Discovery<'_>,
    plugins: &[Plugin],
    lists: &mut Lists<'_>,
) -> Vec<Source> {
    let mut sources = Vec::new();
    for (n, plugin) in plugins.iter().enumerate() {
        let first = scan.catalog.files.len();
        scan.layer(plugin.scope, plugin.folder.clone());
        for dir in plugin.skills() {
            lists.skills.plugin(scan, n, plugin, &dir, first);
        }
        for dir in plugin.commands() {
            lists.commands.collect(scan, n, &dir, first);
        }
        for dir in plugin.hooks() {
            lists.hooks.plugin(scan, n, &dir);
        }
        for (kind, name) in plugin.servers() {
            let file = scan.catalog.files.len();
            scan.file(&name, kind);
            if scan.catalog.files.len() > file {
                let plugin = n;
                sources.push(Source { plugin, kind, file });
            }
        }
        ignored(scan, plugin, first);
        escaped(scan, plugin);
        let data = plugin
            .file()
            .and_then(|f| scan.catalog.files[f].plugin_data.clone());
        for child in &mut scan.catalog.files[first..] {
            child.plugin_root = Some(plugin.folder.clone());
            child.plugin_data.clone_from(&data);
        }
        if let Some(file) = plugin.file() {
            scan.declared_by(first, file);
        }
    }
    sources
}

/// Uses the first content file it can open as the entry point for a bundle without a manifest.
/// Keeps the file's own item as well.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/plugins/bundle-manifest.ts#L443>
pub(in super::super) fn manifestless(scan: &mut Discovery<'_>, plugins: &[Plugin], first: usize) {
    for plugin in plugins.iter().filter(|p| p.manifest.is_none()) {
        let file = (first..scan.catalog.files.len()).find(|&i| {
            scan.catalog.paths[i].starts_with(&plugin.folder)
                && scan.catalog.files[i].problem.is_none()
        });
        let Some(file) = file else {
            continue;
        };
        let (state, reason, related) =
            plugin
                .closed
                .unwrap_or((State::Selected, Reason::DeclaredHere, None));
        let mut fact = Fact::new(Category::Plugins, &plugin.id, state, reason, None);
        fact.related = related.map(|file| file as u32);
        scan.record(file, fact);
    }
}

/// A file that defines servers.
pub(in super::super) struct Source {
    /// The index of the plugin that owns the file.
    pub plugin: usize,
    pub kind: Category,
    pub file: usize,
}

impl Plugin {
    /// Skill paths relative to the plugin root. Claude Code and Cursor also search command
    /// directories for `SKILL.md`. Claude Code also checks agent and output style directories.
    fn skills(&self) -> Vec<String> {
        match self.format {
            Format::Native => self.folders(&[], "skills"),
            Format::Codex => self.instead("skills"),
            Format::Agent => self.folders(&["skills"], ""),
            Format::Cursor => {
                let mut found = self.folders(&["skills"], "skills");
                add(&mut found, self.commands());
                found
            }
            Format::Claude => {
                let mut found = self.folders(&["skills"], "skills");
                add(&mut found, self.commands());
                add(&mut found, self.folders(&["agents"], "agents"));
                add(&mut found, self.folders(&["output-styles"], "outputStyles"));
                found
            }
        }
    }

    /// Command search directories. Only Claude Code and Cursor formats support commands.
    fn commands(&self) -> Vec<String> {
        match self.format {
            Format::Claude => self.folders(&["commands"], "commands"),
            Format::Cursor => {
                let mut found = self.folders(&[".cursor/commands"], "commands");
                add(&mut found, self.folders(&["commands"], ""));
                found
            }
            _ => Vec::new(),
        }
    }

    /// Hook search directories. The default Claude Code path points to a JSON file, so only
    /// directories explicitly listed in the manifest apply.
    fn hooks(&self) -> Vec<String> {
        match self.format {
            Format::Codex => self.instead("hooks"),
            Format::Claude => self.folders(&[], "hooks"),
            _ => Vec::new(),
        }
    }

    /// Files that define servers, with the default paths first.
    fn servers(&self) -> Vec<(Category, String)> {
        let mut found = Vec::new();
        let mut add = |kind, default: &str, key: &str| {
            let mut names = vec![default.to_owned()];
            for text in self.written(key) {
                let local = self.inside(text).unwrap_or_default();
                if !local.is_empty() && !names.contains(&local) {
                    names.push(local);
                }
            }
            names.retain(|name| paths::real_file(&self.folder.join(name)).is_some());
            found.extend(names.into_iter().map(|name| (kind, name)));
        };
        match self.format {
            Format::Native => {}
            Format::Agent => add(Category::Mcp, "mcp.json", ""),
            Format::Codex | Format::Cursor => add(Category::Mcp, ".mcp.json", "mcpServers"),
            Format::Claude => {
                add(Category::Mcp, ".mcp.json", "mcpServers");
                add(Category::LanguageServers, ".lsp.json", "lspServers");
            }
        }
        found
    }

    /// Uses only the directories specified in the manifest, falling back to the default directory
    /// of the same name if none are specified.
    fn instead(&self, key: &str) -> Vec<String> {
        if self.written(key).is_empty() {
            self.folders(&[key], "")
        } else {
            self.folders(&[], key)
        }
    }

    /// Existing default directories plus the directories listed under `key` in the manifest.
    fn folders(&self, defaults: &[&str], key: &str) -> Vec<String> {
        let mut found: Vec<String> = defaults.iter().map(|&dir| dir.to_owned()).collect();
        let written = self.written(key).into_iter();
        add(
            &mut found,
            written.filter_map(|text| self.inside(text)).collect(),
        );
        found.retain(|dir| {
            let real = paths::real_dir(&self.folder.join(dir));
            real.zip(paths::real_dir(&self.folder))
                .is_some_and(|(dir, folder)| dir.starts_with(folder))
        });
        found
    }

    /// Paths specified in a manifest field as a string or a list of strings.
    fn written(&self, key: &str) -> Vec<&str> {
        let texts: Vec<&str> = match self.field(key) {
            // Native manifests accept only lists.
            Some(Value::String(text)) if self.format != Format::Native => vec![text],
            Some(Value::Array(items)) => items.iter().filter_map(Value::as_str).collect(),
            _ => Vec::new(),
        };
        let texts = texts.into_iter().map(str::trim);
        texts.filter(|text| !text.is_empty()).collect()
    }

    /// Converts the path to one relative to the plugin directory. Returns nothing if it leads
    /// outside that directory.
    fn inside(&self, text: &str) -> Option<String> {
        let path = paths::normalize(&self.folder.join(text));
        let local = path.strip_prefix(&self.folder).ok()?;
        Some(local.to_string_lossy().into_owned())
    }
}

/// Adds directories in order, skipping those already present.
fn add(found: &mut Vec<String>, more: Vec<String>) {
    for dir in more {
        if !found.contains(&dir) {
            found.push(dir);
        }
    }
}

/// Identifies the manifest field whose path leads outside the plugin directory. OpenClaw skips that
/// path.
fn escaped(scan: &mut Discovery<'_>, plugin: &Plugin) {
    let Some(file) = plugin.file() else {
        return;
    };
    let fields: &[(&str, Category)] = match plugin.format {
        Format::Native => &[("skills", Category::Skills)],
        Format::Agent => &[],
        _ => &[
            ("skills", Category::Skills),
            ("commands", Category::Commands),
            ("hooks", Category::Hooks),
            ("mcpServers", Category::Mcp),
        ],
    };
    for &(key, kind) in fields {
        let written = plugin.written(key);
        if let Some(text) = written.iter().find(|text| plugin.inside(text).is_none()) {
            let (state, reason) = (State::Invalid, Reason::InvalidDeclaration);
            let index = plugin
                .field(key)
                .and_then(Value::as_array)
                .and_then(|list| {
                    list.iter()
                        .position(|v| v.as_str().map(str::trim) == Some(*text))
                });
            let path = index.map_or_else(|| pointer(&[key]), |n| pointer(&[key, &n.to_string()]));
            let location = plugin.location(&path);
            scan.record(file, Fact::new(kind, key, state, reason, location));
        }
    }
}

/// Lists content OpenClaw detects but doesn't use, including JSON hooks and subagents that aren't
/// packaged as skill directories. The documentation says subagents load as skills, but the skill
/// loader in the source recognizes only `SKILL.md`.
fn ignored(scan: &mut Discovery<'_>, plugin: &Plugin, first: usize) {
    let (hooks, agents, key) = match plugin.format {
        Format::Claude => ("hooks/hooks.json", "agents", "agents"),
        Format::Cursor => (".cursor/hooks.json", ".cursor/agents", "subagents"),
        _ => return,
    };
    let start = scan.catalog.files.len();
    if !paths::missing(&plugin.folder.join(hooks)) {
        scan.file(hooks, Category::Hooks);
    }
    for dir in plugin.folders(&[agents], key) {
        let known: Vec<PathBuf> = scan.catalog.paths[first..].to_vec();
        let rules = TreeRules {
            max_depth: Some(0),
            hidden: false,
            known: &known,
            ..TreeRules::new(&[".md"])
        };
        scan.tree(&dir, Category::Agents, rules);
    }
    for file in start..scan.catalog.files.len() {
        if scan.catalog.files[file].problem.is_some() {
            scan.incomplete_source(file);
            continue;
        }
        let kind = scan.catalog.files[file].kind;
        let name = scan.catalog.entry_name(file);
        let fact = Fact::new(kind, &name, State::Disabled, Reason::NotRead, None);
        scan.record(file, fact);
    }
}
