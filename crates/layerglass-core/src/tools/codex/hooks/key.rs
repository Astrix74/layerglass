//! Codex 0.172.0 stores each hook's enabled state in user configuration by source, event, and two
//! array indices. See
//! <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/hooks/src/lib.rs>.

/// Returns the Codex state key for a handler of a known event. The source is the absolute path of
/// the declaring entry point. Indices start at zero.
pub(super) fn state(source: &str, event: &str, group: u32, handler: u32) -> Option<String> {
    if !crate::tools::codex::texts::event_names().any(|name| name == event) {
        return None;
    }
    let mut label = String::new();
    for c in event.chars() {
        if c.is_ascii_uppercase() && !label.is_empty() {
            label.push('_');
        }
        label.push(c.to_ascii_lowercase());
    }
    Some(format!("{source}:{label}:{group}:{handler}"))
}
