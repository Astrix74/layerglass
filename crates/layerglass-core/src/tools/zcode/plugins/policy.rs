//! Determines whether a plugin is enabled. The switches live under `plugins`. Personal
//! configuration can disable all plugins or remove bundled ones. `enabledPlugins` turns individual
//! plugins on or off, with project configuration taking precedence.
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/plugins/index.ts>
use super::super::configs::{Config, Place, switch};
use super::{Source, Verdict};
use crate::model::declaration::{Reason, State};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

/// Bundled plugins enabled even without an explicit switch, listed without the marketplace name.
/// <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/bootstrap/src/app/official-plugin-definitions.ts>
const ON_BY_DEFAULT: [&str; 11] = [
    "browser-use",
    "documents",
    "image-search",
    "node-repl-host",
    "pdf",
    "plugin-creator",
    "presentations",
    "skill-creator",
    "spreadsheets",
    "zcode-guide",
    "zcode-site",
];

/// The old and current IDs of a renamed bundled plugin. ZCode accepts both in configuration.
/// <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/config/schema.ts>
const RENAMED: (&str, &str) = (
    "zcode-cua@zcode-plugins-official",
    "computer-use@zcode-plugins-official",
);

/// Plugin switches after merging all configurations.
#[derive(Default)]
pub(super) struct Policy {
    /// The personal configuration that disables all plugins.
    closed: Option<usize>,
    /// An unreadable configuration that could contain any switch.
    unread: Option<usize>,
    unread_personal: Option<usize>,
    /// Each plugin's switch and the file that sets it, keyed by plugin ID.
    switches: HashMap<String, (bool, usize)>,
    removed: HashSet<String>,
    pub(super) personal: Option<usize>,
    /// Options the user supplies, keyed by plugin ID.
    options: Map<String, Value>,
}

impl Policy {
    /// Reads configurations in order, starting with personal configuration and then project
    /// configurations from farthest to nearest. Later values take precedence.
    pub(super) fn new<'a>(configs: impl Iterator<Item = &'a Config>) -> Self {
        let mut policy = Self::default();
        for config in configs {
            if config.unknown() {
                if config.place == Place::Personal {
                    policy.unread_personal = Some(config.file);
                }
                policy.unread = Some(config.file);
                policy.switches.clear();
            }
            let Some(doc) = config.used() else {
                continue;
            };
            let section = |key: &str| doc.data.get("plugins")?.get(key);
            let mut switches: HashMap<String, (bool, usize)> = HashMap::new();
            let written = section("enabledPlugins").and_then(Value::as_object);
            for (id, on) in written.into_iter().flatten() {
                let Some(on) = on.as_bool() else { continue };
                let on = on && !migrated_switch(&doc.data, id);
                // If both IDs appear, use the new one.
                if id == RENAMED.0 {
                    switches
                        .entry(RENAMED.1.to_owned())
                        .or_insert((on, config.file));
                } else {
                    switches.insert(id.clone(), (on, config.file));
                }
            }
            policy.switches.extend(switches);
            // Only personal configuration supports the remaining keys.
            if config.place != Place::Personal {
                continue;
            }
            policy.personal = Some(config.file);
            if switch(doc, "/plugins/enabled") == Some(false) {
                policy.closed = Some(config.file);
            }
            let removed = section("suppressedBuiltins").and_then(Value::as_array);
            let removed = removed.into_iter().flatten().filter_map(Value::as_str);
            policy.removed = removed.map(|id| current(id).to_owned()).collect();
            let options = section("options").and_then(Value::as_object);
            for (id, values) in options.into_iter().flatten() {
                if current(id) == id || !options.is_some_and(|all| all.contains_key(current(id))) {
                    policy
                        .options
                        .insert(current(id).to_owned(), values.clone());
                }
            }
        }
        policy
    }

    /// Returns the decision for plugin `id` if it isn't enabled. Returns no result if it's enabled.
    pub(super) fn refuses(&self, id: &str, source: Source) -> Option<Verdict> {
        let off = |file| Some((State::Disabled, Reason::SwitchedOff, file));
        if self.closed.is_some() {
            return off(self.closed);
        }
        if let Some(file) = self.unread_personal {
            return Some((State::Unconfirmed, Reason::IncompleteSource, Some(file)));
        }
        if self.unread.is_some() && !self.switches.contains_key(id) {
            return Some((State::Unconfirmed, Reason::IncompleteSource, self.unread));
        }
        match self.switches.get(id) {
            Some((true, _)) => None,
            Some(&(false, file)) => off(Some(file)),
            None if source == Source::Folder || on_by_default(id) => None,
            None => off(None),
        }
    }

    /// Whether the user uninstalled bundled plugin `id`.
    pub(super) fn removed(&self, id: &str) -> bool {
        self.removed.contains(id)
    }

    /// The options the user supplied for plugin `id`.
    pub(super) fn options(&self, id: &str) -> Value {
        self.options.get(id).cloned().unwrap_or_default()
    }
}

/// The current plugin ID.
pub(in super::super) fn current(id: &str) -> &str {
    if id == RENAMED.0 { RENAMED.1 } else { id }
}

/// Whether the plugin is enabled without an explicit switch.
fn on_by_default(id: &str) -> bool {
    id.strip_suffix(super::OFFICIAL)
        .and_then(|name| name.strip_suffix('@'))
        .is_some_and(|name| ON_BY_DEFAULT.contains(&name))
}

/// If the migration to disable the Visualize plugin by default is incomplete, ZCode first turns it
/// off in this file at startup.
/// <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/config/config-factory.ts#L178-L214>
pub(in super::super) fn migrated_switch(data: &Value, id: &str) -> bool {
    id == "visualize@zcode-plugins-official"
        && data.pointer("/plugins/visualizeDefaultOffMigrated") != Some(&Value::Bool(true))
}
