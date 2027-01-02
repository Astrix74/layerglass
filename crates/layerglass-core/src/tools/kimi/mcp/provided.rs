//! Plugin MCP servers use the full name `plugin-<plugin-id>:<server>`.
//! Configuration files use these names to adjust plugin servers.
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/plugin/app/manager.ts#L660-L676>
use super::super::plugins::{Plugin, inside};
use super::connection::{connects, is_local};
use super::{Context, SERVERS, complete, invalid, settled};
use crate::model::declaration::{Reason, State};
use crate::sources::{
    Discovery,
    json::pointer,
    mcp::{Decision, Entry, Servers},
};
use serde_json::Value;
use std::path::Path;

/// Name prefix for servers supplied by plugins.
pub(super) const PLUGIN: &str = "plugin-";

impl Context<'_> {
    /// Compares the servers supplied by one plugin.
    pub(super) fn plugin(&self, servers: &mut Servers, scan: &mut Discovery<'_>, plugin: &Plugin) {
        let Some(doc) = plugin.manifest.as_ref() else {
            return;
        };
        let Some(entries) = doc.data.get(SERVERS).and_then(Value::as_object) else {
            servers.group(
                scan,
                plugin.file,
                doc,
                &pointer(&[SERVERS]),
                None,
                |_, scan, entry| self.provided(scan, entry, plugin),
            );
            return;
        };
        let mut renamed = std::collections::BTreeMap::new();
        for (name, node) in entries {
            let full = format!("{}{}", prefix(plugin), name.trim());
            renamed.insert(full, (node, doc.at(&[SERVERS, name])));
        }
        let entries = renamed
            .iter()
            .map(|(name, (node, at))| (name, *node, at.clone()));
        servers.entries(scan, plugin.file, entries, |_, scan, entry| {
            self.provided(scan, entry, plugin)
        });
    }

    /// Evaluates one server in a plugin. An invalid server affects only itself. Disabled servers
    /// don't compete with others of the same name.
    fn provided(
        &self,
        scan: &mut Discovery<'_>,
        entry: Entry<'_>,
        plugin: &Plugin,
    ) -> Option<Decision> {
        let node = entry.node;
        let short = &entry.name[prefix(plugin).len()..];
        if short.is_empty() || !connects(node) || !contained(node, &plugin.folder) {
            return Some(invalid(Reason::InvalidDeclaration));
        }
        let choice = plugin
            .servers
            .as_ref()
            .and_then(|(choices, file)| Some((*choices.get(short)?, *file)));
        let verdict = if plugin.closed.is_some() {
            plugin.closed
        } else if !self.policy.server(entry.name, plugin.managed) {
            Some((State::Disabled, Reason::SwitchedOff, self.policy.file()))
        } else if let Some((false, file)) = choice {
            Some((State::Disabled, Reason::SwitchedOff, Some(file)))
        } else if choice.is_none() && node.get("enabled") == Some(&Value::Bool(false)) {
            Some((State::Disabled, Reason::DeclaredHere, None))
        } else {
            None
        };
        if let Some(verdict) = verdict {
            scan.record(entry.file, settled(&entry, verdict));
            return None;
        }
        Some(complete(true))
    }
}

/// The first part of the full name of a server supplied by this plugin.
/// <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/plugin/app/manager.ts#L1477-L1479>
fn prefix(plugin: &Plugin) -> String {
    format!("{PLUGIN}{}:", plugin.id)
}

/// Local servers in plugins can run only system commands or programs whose paths start with `./`
/// and stay inside the plugin. The working directory must also stay inside the plugin.
fn contained(node: &Value, folder: &Path) -> bool {
    if is_local(node) != Some(true) {
        return true;
    }
    let text = |key: &str| node.get(key).and_then(Value::as_str);
    let within = |path: &str| inside(path, folder).is_some();
    let command = text("command").unwrap_or_default();
    let plain = !command.contains('/') && !Path::new(command).is_absolute();
    (plain || within(command)) && text("cwd").is_none_or(within)
}
