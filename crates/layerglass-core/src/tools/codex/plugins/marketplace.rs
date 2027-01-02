//! Codex filters marketplaces by the sources the administrator allows. Layerglass draws a
//! conclusion only when local records provide enough evidence.
//! <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core-plugins/src/marketplace_policy.rs>
use super::{Effective, PluginState, Roots, Value};
use std::path::Path;

/// Registered local built-in marketplaces have fixed directories. If the official curated
/// marketplace isn't registered, uses the official repository URL.
pub(super) fn blocked(
    config: &Effective,
    home: &Path,
    roots: &Roots,
    name: &str,
) -> Option<PluginState> {
    let policy = config.required()?.get("marketplaces")?;
    if policy.get("restrict_to_allowed_sources")?.boolean() != Some(true) {
        return None;
    }
    let market = config
        .resolved()
        .and_then(|v| v.at(&["marketplaces", name]));
    let text = |k| market?.get(k)?.as_str();
    let curated = matches!(name, "openai-curated" | "openai-api-curated");
    let (kind, source, reference) = if market.is_some() {
        let source = text("source");
        if text("source_type") == Some("local") {
            let expected = match name {
                "openai-bundled" | "openai-bundled-alpha" => {
                    Some(home.join(".tmp/bundled-marketplaces").join(name))
                }
                "openai-primary-runtime" => Some(
                    roots
                        .home
                        .join(".cache/codex-runtimes/codex-primary-runtime/plugins")
                        .join(name),
                ),
                _ => None,
            };
            if expected.is_some() && source.map(Path::new) == expected.as_deref() {
                return None;
            }
        }
        (text("source_type"), source, text("ref"))
    } else if curated {
        (
            Some("git"),
            Some("https://github.com/openai/plugins.git"),
            None,
        )
    } else {
        return Some(PluginState::Restricted);
    };
    let Some(list) = policy
        .get("allowed_sources")
        .filter(|v| !v.children.is_empty())
    else {
        return Some(PluginState::Restricted);
    };
    let matches = list.children.iter().any(|entry| {
        let get = |k| entry.get(k).and_then(Value::as_str);
        match (kind, source, get("source")) {
            (Some("git"), Some(url), Some("git")) => {
                get("url") == Some(url) && get("ref").is_none_or(|r| Some(r) == reference)
            }
            (Some("local"), Some(path), Some("local")) => {
                Path::new(path).is_absolute() && get("path") == Some(path)
            }
            _ => false,
        }
    });
    (!matches).then_some(PluginState::ContextUnknown)
}
