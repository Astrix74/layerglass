//! Determines which provider receives requests when the administrator restricts providers through
//! `allowed_model_providers` or `[gateway]`. Listed custom providers use only the definitions in
//! the requirements. User definitions and addresses are ignored. If no provider is selected, the
//! first listed provider wins. A gateway registered through `[gateway]` is always allowed and comes
//! first.
//!
//! `requirements.rs` uses `expand` and `choose` to resolve configuration. `unused.rs` uses
//! `replaced` to explain which user settings have no effect. `provider.rs` uses `allows` to check
//! whether the current selection is permitted. The gateway server may supply more providers, but
//! that list isn't available locally and doesn't count here.
//!
//! Based on `model_provider_requirements.rs` and `requirements_layers/gateway.rs` in Codex 0.180.0
//! (<https://github.com/openai/codex/tree/rust-v0.180.0/codex-rs/config/src>).

use super::Value;
use crate::model::Source;

/// The key for the provider list.
const LIST: &str = "allowed_model_providers";
/// The table that registers the gateway. Its name is also the gateway's provider ID.
const GATEWAY: &str = "gateway";
/// The table of provider definitions.
const DEFINITIONS: &str = "model_providers";
/// The key that selects a provider.
const CHOICE: &str = "model_provider";
/// The built-in provider's ID. It needs no definition.
const OPENAI: &str = "openai";

/// Checks whether the requirements restrict providers.
fn restricts(required: &Value) -> bool {
    required.get(LIST).is_some() || required.get(GATEWAY).is_some()
}

/// Checks whether the list includes `id`. A registered gateway needn't appear explicitly in the
/// list.
fn listed(required: &Value, id: &str) -> bool {
    (id == GATEWAY && required.get(GATEWAY).is_some())
        || required.get(LIST).is_some_and(|list| {
            list.children
                .iter()
                .any(|allowed| allowed.as_str() == Some(id))
        })
}

/// Checks whether the administrator allows `id`. When restrictions apply, the provider must be
/// listed, no other provider may be mandated, and any required definition must come from the
/// administrator.
pub(in crate::tools::codex) fn allows(required: &Value, id: &str) -> bool {
    if !restricts(required) {
        return true;
    }
    let pinned = required.get(CHOICE).and_then(Value::as_str);
    let defined = id == OPENAI
        || (id == GATEWAY && required.get(GATEWAY).is_some())
        || required.at(&[DEFINITIONS, id]).is_some();
    listed(required, id) && pinned.is_none_or(|pin| pin == id) && defined
}

/// Keys in user and machine configuration that no longer apply once providers are restricted. If
/// the list includes a provider that supports ChatGPT sign-in, the administrator also determines
/// its address.
pub(in crate::tools::codex::config) fn replaced(required: &Value) -> Vec<&'static str> {
    if !restricts(required) {
        return Vec::new();
    }
    let mut keys = vec![DEFINITIONS, "openai_base_url"];
    let signed_in = required.get(LIST).is_some_and(|list| {
        list.children
            .iter()
            .filter_map(Value::as_str)
            .any(|id| id == OPENAI || uses_chatgpt(required, id))
    });
    if signed_in {
        keys.push("chatgpt_base_url");
    }
    keys
}

/// Checks whether this custom provider is OpenAI under another ID and still sends requests to the
/// ChatGPT address.
fn uses_chatgpt(required: &Value, id: &str) -> bool {
    let field = |name| {
        required
            .at(&[DEFINITIONS, id, name])
            .and_then(Value::as_str)
    };
    field("name") == Some("OpenAI")
        && field("base_url")
            .is_none_or(|url| url.trim_end_matches('/').ends_with("/backend-api/codex"))
}

/// Lists `[gateway]` as a provider too. The gateway's own `base_url` supplies its address.
pub(super) fn expand(required: &mut Value) {
    let Some(gateway) = required.get(GATEWAY).cloned() else {
        return;
    };
    let provider = gateway.decides(GATEWAY, GATEWAY, None);
    match required.get_mut(DEFINITIONS) {
        Some(definitions) => definitions.set(provider),
        None => {
            let mut definitions = gateway.decides(DEFINITIONS, GATEWAY, None);
            definitions.children = vec![provider];
            required.set(definitions);
        }
    }
}

/// Uses the administrator's default if no provider is selected. If a gateway is registered, also
/// uses it when the user selects a provider outside the list.
pub(super) fn choose<'a>(config: &mut Value<'a>, required: &Value<'a>) {
    let chosen = config.get(CHOICE);
    if let Some(gateway) = required.get(GATEWAY) {
        let kept = chosen.is_some_and(|value| {
            value.source != Source::User || value.as_str().is_some_and(|id| listed(required, id))
        });
        if !kept {
            config.set(gateway.decides(CHOICE, GATEWAY, Some(GATEWAY)));
        }
    } else if chosen.is_none()
        && let Some(first) = required.get(LIST).and_then(|list| list.children.first())
    {
        config.set(first.decides(CHOICE, LIST, None));
    }
}
