//! Registers skill, agent, command and system prompt files in plugins. The manifest specifies their
//! locations in `skills`, `agents`, `commands` and `systemPromptPath`. The `hooks` and `mcp`
//! modules read hooks and MCP servers directly from the manifest.
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/plugin/app/manifest.ts>
use super::super::directories::register;
use super::super::extensions::Extensions;
use super::{Plugins, manifest};
use crate::fs::paths;
use crate::model::declaration::Category;
use crate::sources::{Discovery, TreeRules};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// A command file in a plugin.
pub(in super::super) struct Command {
    pub file: usize,
    /// The owning plugin's position in [`Plugins::list`].
    pub plugin: usize,
    /// The name derived from the path, with segments separated by `/`. A name in the front matter
    /// takes precedence.
    pub name: String,
}

impl Plugins {
    /// Registers the files in plugin `n`. An unreadable manifest leaves the plugin's contents
    /// unknown.
    pub(super) fn contents(
        &mut self,
        scan: &mut Discovery<'_>,
        n: usize,
        extensions: &mut Extensions,
    ) {
        let plugin = &self.list[n];
        let Some(doc) = &plugin.manifest else {
            return;
        };
        let (data, folder, file) = (&doc.data, plugin.folder.clone(), plugin.file);
        let (skills, agents) = (
            folders(data, "skills", &folder),
            folders(data, "agents", &folder),
        );
        let commands = manifest::listed(data, "commands", &folder).unwrap_or_default();
        let prompt = data
            .get("systemPromptPath")
            .and_then(Value::as_str)
            .and_then(|text| manifest::inside(text.trim(), &folder));
        let written = |key: &str| data.get(key).is_some();
        let (has_skills, has_agents) = (written("skills"), written("agents"));

        let first = scan.catalog.files.len();
        let scope = scan.catalog.files[file].scope;
        scan.layer(scope, folder.clone());
        for dir in &skills {
            extensions.plugin_skills(scan, n, &text(dir));
        }
        if !has_skills {
            // Without a `skills` field, the plugin directory itself can be a skill.
            extensions.plugin_root_skill(scan, n);
        }
        for dir in &agents {
            extensions.plugin_agents(scan, n, &text(dir));
        }
        if !has_agents {
            extensions.plugin_agents(scan, n, "agents");
        }
        for path in commands.into_iter().flatten() {
            self.command_files(scan, n, &path);
        }
        if let Some(path) = prompt
            && let Some(file) = register(scan, &text(&path), Category::SystemPrompt)
        {
            self.prompts.push((n, file));
        }
        scan.declared_by(first, file);
        for child in &mut scan.catalog.files[first..] {
            child.plugin_root = Some(folder.clone());
        }
    }

    /// Registers a command location from the manifest. Each `.md` file in the directory or its
    /// subdirectories defines one command.
    fn command_files(&mut self, scan: &mut Discovery<'_>, n: usize, local: &Path) {
        let start = scan.root.join(local);
        let first = scan.catalog.files.len();
        let base = if paths::real_dir(&start).is_some() {
            let rules = TreeRules {
                follow_links: false,
                ..TreeRules::new(&[".md"])
            };
            scan.tree(&text(local), Category::Commands, rules);
            start.as_path()
        } else if start.extension().is_some_and(|ext| ext == "md") {
            register(scan, &text(local), Category::Commands);
            start.parent().unwrap_or(&start)
        } else {
            return;
        };
        for file in first..scan.catalog.files.len() {
            let path = scan.catalog.paths[file].with_extension("");
            let parts = path.strip_prefix(base).unwrap_or(&path).components();
            let parts: Vec<_> = parts
                .map(|part| part.as_os_str().to_string_lossy())
                .collect();
            self.commands.push(Command {
                file,
                plugin: n,
                name: parts.join("/"),
            });
        }
    }
}

/// Usable directories listed in a directory field. Skips missing and invalid entries. The manifest
/// already explains invalid entries.
fn folders(manifest: &Value, key: &str, folder: &Path) -> Vec<PathBuf> {
    let listed = manifest::listed(manifest, key, folder).unwrap_or_default();
    listed
        .into_iter()
        .flatten()
        .filter(|local| paths::real_dir(&folder.join(local)).is_some())
        .collect()
}

/// The relative path as text.
fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}
