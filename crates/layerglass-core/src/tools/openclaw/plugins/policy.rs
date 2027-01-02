//! The global switch, deny list and explicit disable switches take priority. After workspace
//! checks, selected memory and context plugins can bypass the allow list.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/plugins/config-activation-shared.ts>
use crate::tools::openclaw::merged::Node;
use std::collections::{BTreeMap, HashSet};

/// The memory plugin bundled with OpenClaw and used when none is selected.
const MEMORY: &str = "memory-core";

/// Plugin sources in OpenClaw search order.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Place {
    /// Listed in `plugins.load.paths`. Takes precedence over all other plugins with the same name.
    Configured,
    /// The workspace's `.openclaw/extensions` directory. Disabled by default.
    Workspace,
    /// The `extensions` directory under the configuration directory.
    Shared,
}

/// Configured plugin policy. Compares IDs without regard to case.
pub(super) struct Policy {
    /// The configuration that disables all plugins.
    closed: Option<usize>,
    /// Allowed plugins. An omitted list imposes no restrictions.
    allow: (HashSet<String>, Option<usize>),
    deny: (HashSet<String>, Option<usize>),
    switches: BTreeMap<String, (Option<bool>, usize)>,
    /// The selected memory plugin, or no plugin for `none`.
    memory: Option<String>,
    /// The selected context plugin.
    context: Option<String>,
    slots: Option<usize>,
}

impl Policy {
    /// Reads `plugins` from the configuration.
    pub(super) fn new(root: &Node) -> Self {
        let get = |path: &[&str]| root.get("plugins").and_then(|plugins| plugins.at(path));
        let names = |key: &str| {
            let list = get(&[key]);
            let names = list
                .into_iter()
                .flat_map(Node::texts)
                .map(|(name, _)| name.to_lowercase())
                .collect();
            (names, list.map(|list| list.place.file))
        };
        let slot = |key: &str| {
            let name = get(&["slots", key])?.text()?.trim().to_lowercase();
            (!name.is_empty()).then_some(name)
        };
        let enabled = get(&["enabled"]);
        Self {
            closed: enabled
                .filter(|on| on.switch() == Some(false))
                .map(|on| on.place.file),
            allow: names("allow"),
            deny: names("deny"),
            switches: get(&["entries"])
                .into_iter()
                .flat_map(Node::members)
                .map(|(id, entry)| {
                    let on = entry.get("enabled").and_then(Node::switch);
                    (id.trim().to_lowercase(), (on, entry.place.file))
                })
                .collect(),
            memory: slot("memory")
                .or_else(|| Some(MEMORY.to_owned()))
                .filter(|name| name != "none"),
            context: slot("contextEngine"),
            slots: get(&["slots"]).map(|slots| slots.place.file),
        }
    }

    /// Checks whether the plugin is disabled. If so, returns the configuration that disables it.
    /// The inner option is empty if no switch is specified.
    pub(super) fn refuses(&self, id: &str, place: Place, memory: bool) -> Option<Option<usize>> {
        let id = id.to_lowercase();
        let (switch, source) = match self.switches.get(&id) {
            Some((switch, file)) => (*switch, Some(*file)),
            None => (None, None),
        };
        let allowed = self.allow.0.contains(&id);
        let chosen = self.context.as_ref() == Some(&id);
        if self.closed.is_some() {
            Some(self.closed)
        } else if self.deny.0.contains(&id) {
            Some(self.deny.1)
        } else if switch == Some(false) {
            Some(source)
        } else if place == Place::Workspace && !allowed && switch != Some(true) && !chosen {
            Some(None)
        } else if self.memory.as_ref() == Some(&id) || chosen {
            None
        } else if !self.allow.0.is_empty() && !allowed {
            Some(self.allow.1)
        } else if memory {
            // Only the selected memory plugin is enabled.
            Some(self.slots)
        } else {
            None
        }
    }
}
