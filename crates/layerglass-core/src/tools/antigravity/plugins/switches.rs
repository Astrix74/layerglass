//! Determines which plugins are enabled. User choices live only in `~/.gemini/config/config.json`
//! and are keyed by plugin folder name. If no choice is recorded, checks `disabled` in the manifest
//! and then whether any MCP variables require user input. See
//! <https://antigravity.google/docs/plugins/>.
use super::super::sources::Shared;
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{
    Discovery, Fact,
    json::{Document, pointer},
};
use serde_json::Value;

/// The state file shared with the app, relative to the shared customization directory.
pub(super) const STATE: &str = "config.json";

const SWITCHES: &str = "plugins";

/// Which plugins the user has enabled or disabled.
#[derive(Default)]
pub(crate) struct Switches {
    state: Option<(usize, Document)>,
    /// The state file exists but can't be read.
    unread: Option<usize>,
}

impl Switches {
    /// Registers and reads the state file for this layer. Lists only the names of other keys
    /// because they're undocumented.
    pub(crate) fn read(scan: &mut Discovery<'_>) -> Self {
        let Some(file) = scan.register_file_index(STATE, Category::Settings) else {
            return Self::default();
        };
        if scan.catalog.files[file].problem.is_some() {
            scan.incomplete_source(file);
            return Self {
                state: None,
                unread: Some(file),
            };
        }
        let Some(doc) = scan.json(file) else {
            return Self {
                state: None,
                unread: Some(file),
            };
        };
        for key in doc
            .data
            .as_object()
            .into_iter()
            .flat_map(|data| data.keys())
        {
            if key == "$schema" {
                continue;
            }
            let (state, reason) = if key == SWITCHES {
                (State::Selected, Reason::DeclaredHere)
            } else {
                (State::Declared, Reason::LoadingNotChecked)
            };
            let location = doc.at(&[key]);
            scan.record(
                file,
                Fact::new(Category::Settings, key, state, reason, location),
            );
        }
        Self {
            state: Some((file, doc)),
            unread: None,
        }
    }

    /// Whether the user enabled or disabled the plugin for this folder and which file records that
    /// choice.
    fn of(&self, folder: &str) -> Option<(bool, usize)> {
        let (file, doc) = self.state.as_ref()?;
        let path = pointer(&[SWITCHES, folder, "enabled"]);
        Some((doc.data.pointer(&path)?.as_bool()?, *file))
    }
}

/// Determines whether the plugin is enabled from the user's setting, the manifest, and MCP
/// variables.
pub(super) fn switch(
    scan: &mut Discovery<'_>,
    fact: &mut Fact,
    folder: &str,
    manifest: &Document,
    switches: &Switches,
    servers: &[(Shared, Option<usize>)],
) {
    if let Some((on, file)) = switches.of(folder) {
        if !on {
            fact.set(State::Disabled, Reason::SwitchedOff, Some(file));
        }
    } else if let Some(file) = switches.unread {
        fact.set(State::Unconfirmed, Reason::IncompleteSource, Some(file));
    } else if manifest.data.get("disabled") == Some(&Value::Bool(true)) {
        fact.set(State::Disabled, Reason::DeclaredHere, None);
    } else if servers
        .iter()
        .any(|(shared, _)| needs_variables(scan, shared.file))
    {
        // Plugins that require variable values stay disabled until the user enables them.
        fact.set(State::Disabled, Reason::SwitchedOff, None);
    }
}

/// Checks whether the plugin's MCP servers require the user to supply variables first.
fn needs_variables(scan: &mut Discovery<'_>, file: usize) -> bool {
    if scan.catalog.files[file].problem.is_some() {
        return false;
    }
    let Some(doc) = scan.json(file) else {
        return false;
    };
    let servers = doc.data.get("mcpServers").and_then(Value::as_object);
    servers.is_some_and(|servers| {
        servers.values().any(|server| {
            let variables = server.get("variables").and_then(Value::as_array);
            variables.is_some_and(|variables| !variables.is_empty())
        })
    })
}
