//! User-installed plugins. The installation record gives each plugin's location, enabled state and
//! individual server switches. The manifest on disk must match the record.
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/plugin/app/store.ts>
use super::super::configured::HIDDEN;
use super::super::directories::register;
use super::super::policy::Policy;
use super::availability::Availability;
use super::manifest::{self, Found};
use super::{Plugin, Plugins, Verdict, folder_name, read};
use crate::format::json::Step;
use crate::model::declaration::{Category, Reason, Scope, State};
use crate::sources::{At, Discovery, Fact, json::pointer};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

impl Plugins {
    /// Reads installation records from `file` one by one and matches them to manifests in `copies`.
    /// A copy without an installation record is no longer in use.
    pub(super) fn installed(
        &mut self,
        scan: &mut Discovery<'_>,
        file: usize,
        mut copies: Vec<Found>,
        home: &Path,
        policy: &Policy,
        availability: &Availability,
    ) {
        let Some(records) = self.records(scan, file) else {
            return;
        };
        // For each ID, use the last record that loads successfully and keep the position of the
        // first successful load.
        // <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/plugin/app/manager.ts#L529-L551>
        let mut selected: HashMap<&str, (Plugin, Option<Verdict>)> = HashMap::new();
        let mut order = Vec::new();
        for (n, record) in records.iter().enumerate() {
            let at = || At::Path(vec![Step::Name("plugins".into()), Step::Place(n)]);
            let Some(id) = record.get("id").and_then(Value::as_str) else {
                let (state, reason) = (State::Invalid, Reason::InvalidDeclaration);
                let fact = Fact::new(Category::Plugins, "plugins", state, reason, at());
                scan.record(file, fact);
                continue;
            };
            let verdict = self
                .verdict(id, record, file, policy)
                .or_else(|| availability.verdict(record, scan.desktop));
            let root = record.get("root").and_then(Value::as_str).unwrap_or("");
            let root = scan.roots.resolve(root, home);
            let found = match copies.iter().position(|copy| same(&copy.folder, &root)) {
                Some(at) => Ok(copies.swap_remove(at)),
                None => match selected.get(id) {
                    Some((prior, _)) if same(&prior.folder, &root) => Ok(Found {
                        folder: prior.folder.clone(),
                        file: prior.file,
                    }),
                    _ => elsewhere(scan, &root, home),
                },
            };
            let found = match found {
                Ok(found) => found,
                Err(reason) => {
                    // There's no manifest to register. Identify this plugin in the installation
                    // record.
                    let (state, reason, related) =
                        verdict.unwrap_or((State::Unconfirmed, reason, None));
                    if state == State::Unconfirmed {
                        self.unread = self.unread.or(Some(file));
                    }
                    let mut fact = Fact::new(Category::Plugins, id, state, reason, at());
                    fact.related = related
                        .filter(|&other| other != file)
                        .map(|other| other as u32);
                    scan.record(file, fact);
                    continue;
                }
            };
            let manifest = read(scan, found.file);
            let plugin = Plugin {
                id: id.to_owned(),
                file: found.file,
                folder: found.folder,
                manifest,
                managed: false,
                closed: None,
                servers: Some((servers(record), file)),
            };
            if plugin
                .manifest
                .as_ref()
                .is_none_or(|doc| manifest::mistake(&doc.data, &plugin.folder).is_some())
            {
                self.add(scan, plugin, None);
                continue;
            }
            if let Some((prior, _)) = selected.insert(id, (plugin, verdict)) {
                if prior.file != found.file {
                    let mut fact = Fact::new(
                        Category::Plugins,
                        id,
                        State::Overridden,
                        Reason::HigherPriority,
                        None,
                    );
                    fact.related = Some(found.file as u32);
                    scan.record(prior.file, fact);
                }
            } else {
                order.push(id);
            }
        }
        for id in order {
            if let Some((plugin, verdict)) = selected.remove(id) {
                self.add(scan, plugin, verdict);
            }
        }
        for copy in copies {
            let name = folder_name(&copy.folder);
            let fact = Fact::new(
                Category::Plugins,
                &name,
                State::Disabled,
                Reason::NotRead,
                None,
            );
            scan.record(copy.file, fact);
        }
    }

    /// All entries in the installation record. If the record is unreadable, notes that other
    /// plugins may exist.
    fn records(&mut self, scan: &mut Discovery<'_>, file: usize) -> Option<Vec<Value>> {
        if scan.catalog.files[file].problem.is_some() {
            scan.incomplete_source(file);
            self.unread = Some(file);
            return None;
        }
        let Some(mut doc) = scan.json(file) else {
            if !scan.reject_malformed(file) {
                self.unread = Some(file);
            }
            return None;
        };
        if let Some(Value::Array(records)) = doc.data.get_mut("plugins").map(Value::take) {
            return Some(records);
        }
        let fact = Fact::new(
            Category::Plugins,
            "plugins",
            State::Invalid,
            Reason::InvalidDeclaration,
            doc.at(&["plugins"]),
        );
        scan.record(file, fact);
        None
    }

    /// Checks the installation record, administrator restrictions and any administrator plugin with
    /// the same name to determine whether the plugin can be enabled. Returns no decision if it can.
    fn verdict(&self, id: &str, record: &Value, file: usize, policy: &Policy) -> Option<Verdict> {
        let managed = self
            .list
            .iter()
            .find(|plugin| plugin.managed && plugin.id == id && plugin.closed.is_none());
        if let Some(managed) = managed {
            Some((
                State::Overridden,
                Reason::HigherPriority,
                Some(managed.file),
            ))
        } else if record.get("enabled") != Some(&Value::Bool(true)) {
            Some((State::Disabled, Reason::SwitchedOff, Some(file)))
        } else if !policy.plugin(id, false) {
            Some((State::Disabled, Reason::SwitchedOff, policy.file()))
        } else {
            None
        }
    }
}

/// Whether the recorded location matches this directory. The record stores the resolved path, but
/// the registered path may pass through links.
fn same(folder: &Path, root: &Path) -> bool {
    folder == root || crate::fs::paths::real_dir(folder).is_some_and(|real| real == root)
}

/// A plugin outside the copies directory. Reads only plugins within Kimi's user directory or the
/// home directory and gives a reason when it can't read one.
fn elsewhere(scan: &mut Discovery<'_>, root: &Path, home: &Path) -> Result<Found, Reason> {
    let user = scan.roots.home.clone();
    let bases = [(Scope::Personal, home), (Scope::Configured, user.as_path())];
    let scope = scan.declared_folder(root, &bases, HIDDEN)?;
    scan.layer(scope, root.to_path_buf());
    let mut used: Option<Found> = None;
    for name in manifest::NAMES {
        let Some(file) = register(scan, name, Category::Plugins) else {
            continue;
        };
        match &used {
            Some(used) => manifest::shadowed(scan, file, used),
            None => {
                used = Some(Found {
                    folder: root.to_path_buf(),
                    file,
                });
            }
        }
    }
    // Subsequent copies still use the user directory as their base.
    scan.layer(Scope::Personal, home.to_path_buf());
    used.ok_or(Reason::IncompleteSource)
}

/// The user's switches for individual servers in a plugin.
fn servers(record: &Value) -> HashMap<String, bool> {
    let switches = record.pointer(&pointer(&["capabilities", "mcpServers"]));
    switches
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(name, switch)| Some((name.clone(), switch.get("enabled")?.as_bool()?)))
        .collect()
}
