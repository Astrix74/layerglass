//! Installed plugins, their enabled states and their contents. Installation records live in
//! `plugins/installed.json` and plugin copies in `plugins/managed`. Administrators can also
//! distribute plugins in the system directory. A plugin's skills, agents, commands, hooks, MCP
//! servers and system prompts load only when the plugin is enabled. See
//! <https://moonshotai.github.io/kimi-code/en/customization/plugins> and
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/plugin/app/manager.ts>.
/// Clients and operating systems supported by each plugin.
mod availability;
/// Skill, agent, command and prompt files in plugins.
mod contents;
/// User-installed plugins.
mod installed;
/// Strict checks for administrator plugins.
mod managed;
/// Manifest locations and validation.
mod manifest;
/// System prompts added by plugins.
mod prompt;

pub(super) use contents::Command;
pub(super) use manifest::{Found, NAMES, find, inside};
pub(super) use prompt::apply as prompts;

use super::directories::register;
use super::extensions::Extensions;
use super::policy::Policy;
use crate::model::declaration::{Category, Reason, Scope, State};
use crate::sources::{Discovery, Fact, declarations::described, json::Document};
use availability::Availability;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The installation record's path relative to Kimi's user directory.
const INSTALLED: &str = "plugins/installed.json";

/// The directory holding plugin copies, relative to Kimi's user directory. Removing a plugin
/// deletes only its installation record. The copy stays here.
const COPIES: &str = "plugins/managed";

/// The state, reason and deciding file for content that doesn't take effect.
pub(super) type Verdict = (State, Reason, Option<usize>);

/// A plugin installed by the user or supplied by the administrator.
pub(super) struct Plugin {
    /// The ID included in skill, command and server names.
    pub id: String,
    pub file: usize,
    pub folder: PathBuf,
    pub manifest: Option<Document>,
    pub managed: bool,
    /// The decision for each item in the plugin when the entire plugin is disabled.
    pub closed: Option<Verdict>,
    /// Servers the user explicitly enabled or disabled and the file recording those choices.
    pub servers: Option<(HashMap<String, bool>, usize)>,
}

/// All plugins in load order.
#[derive(Default)]
pub(super) struct Plugins {
    /// Plugins whose manifests were found, with administrator plugins first.
    pub list: Vec<Plugin>,
    pub commands: Vec<Command>,
    /// System prompt files added by plugins, paired with each owning plugin's position in `list`.
    pub prompts: Vec<(usize, usize)>,
    /// An unreadable installation record or one listing an enabled plugin whose manifest is
    /// missing. The plugin could supply any content.
    pub unread: Option<usize>,
}

/// Registers installation records, manifests and files inside plugins. `home` is Kimi's user
/// directory and `managed` contains plugins supplied by the administrator.
pub(super) fn collect(
    scan: &mut Discovery<'_>,
    home: &Path,
    managed: Vec<Found>,
    policy: &Policy,
    extensions: &mut Extensions,
) -> Plugins {
    let mut plugins = Plugins::default();
    for found in managed {
        plugins.managed(scan, found, policy);
    }
    scan.layer(Scope::Personal, home.to_path_buf());
    if let Some(file) = register(scan, INSTALLED, Category::Plugins) {
        scan.catalog.files[file].quiet = true;
        let availability = Availability::read(scan);
        let copies = manifest::find(scan, COPIES);
        plugins.installed(scan, file, copies, home, policy, &availability);
    }
    for n in 0..plugins.list.len() {
        plugins.contents(scan, n, extensions);
    }
    plugins
}

impl Plugins {
    /// Adds a plugin supplied by the administrator.
    fn managed(&mut self, scan: &mut Discovery<'_>, found: Found, policy: &Policy) {
        let manifest = read(scan, found.file);
        let written = manifest
            .as_ref()
            .and_then(|doc| manifest::name(&doc.data))
            .map(str::to_lowercase);
        let id = written.unwrap_or_else(|| folder_name(&found.folder));
        let verdict = (!policy.plugin(&id, true))
            .then(|| (State::Disabled, Reason::SwitchedOff, policy.file()));
        self.add(
            scan,
            Plugin {
                id,
                file: found.file,
                folder: found.folder,
                manifest,
                managed: true,
                closed: None,
                servers: None,
            },
            verdict,
        );
    }

    /// Records the decision on the plugin's manifest and adds the plugin to the list. `verdict` is
    /// the decision based on conditions outside the manifest.
    fn add(&mut self, scan: &mut Discovery<'_>, mut plugin: Plugin, verdict: Option<Verdict>) {
        let file = plugin.file;
        let mut fact = Fact::new(
            Category::Plugins,
            &plugin.id,
            State::Selected,
            Reason::DeclaredHere,
            None,
        );
        match &plugin.manifest {
            Some(doc) => {
                let text = |key: &str| doc.data.get(key).and_then(Value::as_str);
                fact.at = manifest::location(doc, "name").field();
                fact.value = text("version").and_then(described);
                fact.description = text("description").and_then(described);
                if plugin.managed
                    && let Some(key) = managed::mistake(&plugin, &self.list, &doc.data)
                {
                    fact.set(State::Invalid, Reason::InvalidDeclaration, None);
                    fact.at = manifest::location(doc, key).field();
                } else if let Some((state, reason, related)) = verdict {
                    fact.set(state, reason, related);
                } else if let Some(key) = manifest::mistake(&doc.data, &plugin.folder) {
                    fact.set(State::Invalid, Reason::InvalidDeclaration, None);
                    fact.at = manifest::location(doc, key).field();
                }
            }
            None => {
                // If the manifest is unreadable or has a syntax error, the reason is already
                // recorded against it.
                if scan.catalog.files[file].problem.is_some() || !scan.reject_malformed(file) {
                    self.unread = self.unread.or(Some(file));
                }
                return;
            }
        }
        // Items inherit the plugin's status. Point to the decision on the plugin manifest for the
        // reason.
        plugin.closed = match (fact.state, fact.reason) {
            (State::Selected, _) => None,
            (State::Invalid, _) => Some((State::Disabled, Reason::InvalidSibling, Some(file))),
            (state @ State::Overridden, reason) => {
                Some((state, reason, fact.related.map(|other| other as usize)))
            }
            (state, reason) => Some((state, reason, Some(file))),
        };
        scan.catalog.files[file].plugin_root = Some(plugin.folder.clone());
        scan.record(file, fact);
        self.list.push(plugin);
    }
}

/// Reads one manifest and records the reason on the manifest if the read fails.
fn read(scan: &mut Discovery<'_>, file: usize) -> Option<Document> {
    if scan.catalog.files[file].problem.is_some() {
        scan.incomplete_source(file);
        return None;
    }
    scan.json(file)
}

/// The name of the plugin directory.
fn folder_name(folder: &Path) -> String {
    let name = folder.file_name().unwrap_or_default();
    crate::redact::mask(&name.to_string_lossy())
}
