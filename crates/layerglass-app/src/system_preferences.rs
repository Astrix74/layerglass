//! Passes the system preference domains and keys defined by the core to Swift. The native UI
//! watches them for changes while the core still reads and masks their values.

use std::collections::HashMap;

use layerglass_core::PreferenceKey;

/// Returns fixed preference keys grouped by domain so Swift can register for system change
/// notifications. Returns names without reading values. Key names follow `PreferenceKey`, which the
/// core defines based on the official Codex managed configuration documentation.
#[uniffi::export]
pub fn system_preference_keys() -> HashMap<String, Vec<String>> {
    let mut domains = HashMap::<String, Vec<String>>::new();
    for key in [PreferenceKey::CodexConfig, PreferenceKey::CodexRequirements] {
        domains
            .entry(key.domain().to_owned())
            .or_default()
            .push(key.key().to_owned());
    }
    domains
}
