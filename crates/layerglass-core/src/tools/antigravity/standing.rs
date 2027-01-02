//! An item's status before resolving name conflicts. It depends on whether the owning plugin is
//! enabled, a manifest excludes the item, and the project is trusted.
use super::layers::Tier;
use super::sources::{Entry, Shared, Sources};
use crate::model::declaration::{Reason, State};
use crate::sources::Fact;
use std::collections::HashMap;

/// The conditions that determine an item's status.
pub(super) struct Standing {
    /// Whether the current directory is trusted. Keeps the settings file ID if the trust list can't
    /// be read.
    pub trusted: Result<bool, usize>,
    /// Reasons why plugins aren't enabled, keyed by manifest ID. Enabled plugins have no entry.
    pub plugins: HashMap<usize, (State, Reason)>,
}

impl Standing {
    /// Records the status of a rule, skill, agent, plugin, or workflow in the result.
    pub(super) fn apply(&self, fact: &mut Fact, sources: &Sources, entry: &Entry) {
        // Only a plugin's own manifest affects its contents. No manifest affects skills directories
        // read exclusively by the CLI.
        let plugin = entry.plugin.as_ref().map(|(_, file)| *file);
        let excluded = sources.excluded.iter().find(|item| {
            item.kind == entry.kind && item.plugin == plugin && item.filter.excludes(&entry.local)
        });
        match excluded {
            Some(item) if entry.tier != Tier::CliOnly => {
                fact.set(State::Disabled, Reason::SwitchedOff, Some(item.file));
            }
            _ => self.settle(fact, entry.tier, entry.plugin.as_ref()),
        }
    }

    /// Records the status of a hook or MCP file in the result for one of its items.
    pub(super) fn document(&self, fact: &mut Fact, shared: &Shared) {
        self.settle(fact, shared.tier, shared.plugin.as_ref());
    }

    /// Handles a plugin that isn't enabled or a project that isn't yet trusted.
    fn settle(&self, fact: &mut Fact, tier: Tier, plugin: Option<&(String, usize)>) {
        let closed = plugin.and_then(|(_, file)| Some((*file, *self.plugins.get(file)?)));
        if let Some((file, (state, reason))) = closed {
            fact.set(state, reason, Some(file));
        } else if tier.in_project() {
            match self.trusted {
                Ok(true) => {}
                Ok(false) => fact.set(State::Unconfirmed, Reason::TrustRequired, None),
                Err(file) => fact.set(State::Unconfirmed, Reason::IncompleteSource, Some(file)),
            }
        }
    }
}
