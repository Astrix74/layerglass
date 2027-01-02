//! Identifies keys superseded by other settings. `layers.rs` removes them after merging ordinary
//! layers and before applying managed requirements. Project settings show why.

use super::layers::Layer;
use super::merge::{Value, limits, providers};
use crate::model::ConfigIgnored;

const SANDBOX: [&str; 2] = ["sandbox_mode", "sandbox_workspace_write"];
/// The key that selects a permission profile by name.
const NAMED: &str = "default_permissions";

/// Returns unused top-level keys and their reasons. `layers` runs from lowest to highest priority,
/// and `required` holds the managed requirements that can be confirmed.
pub(super) fn find(
    layers: &[Layer],
    required: Option<&Value>,
) -> Vec<(&'static str, ConfigIgnored)> {
    let mut unused: Vec<_> = required
        .map_or_else(Vec::new, providers::replaced)
        .into_iter()
        .map(|key| (key, ConfigIgnored::ManagedProviders))
        .collect();
    unused.extend(
        permissions(layers, required)
            .iter()
            .map(|key| (*key, ConfigIgnored::OtherPermissions)),
    );
    unused
}

/// Only one form determines permissions. The highest-priority file that uses either form wins. If
/// it uses both, `default_permissions` takes precedence. When the administrator restricts
/// permission profiles, selection is always by name. Return the keys to exclude even if they aren't
/// present in the files.
///
/// Based on `resolve_permission_config` in `permission_config.rs` in Codex 0.180.0
/// (<https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/permission_config.rs>).
fn permissions(layers: &[Layer], required: Option<&Value>) -> &'static [&'static str] {
    if required.is_some_and(|required| required.get(limits::PERMISSIONS).is_some()) {
        return &SANDBOX;
    }
    let highest = layers.iter().rev().find_map(|layer| {
        let opened = layer.opened.as_ref()?;
        let root = opened.json()?.node;
        if root.get(NAMED).is_some() {
            Some(true)
        } else {
            root.get(SANDBOX[0]).map(|_| false)
        }
    });
    match highest {
        Some(true) => &SANDBOX,
        Some(false) => &[NAMED],
        None => &[],
    }
}
