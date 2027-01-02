//! Resolves models and providers from merged fields. A credential conflict affects only the item in
//! question. See
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/account/src/provider-credential.ts#L19-L81>
//! and
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/providerCatalog/catalog/model/model-auth.ts#L28-L70>.
use super::{Configs, Fact, Policy, Reason, State, Value};

impl Configs {
    /// The policy checks the merged provider type and ID along with the model's actual name and
    /// alias.
    pub(super) fn model_allowed(&self, alias: &str, policy: &Policy) -> bool {
        let text = |path: &[&str]| self.effective(path).and_then(|(_, value)| value.as_str());
        let model = |key: &str| text(&["models", alias, key]);
        let id = model("name").or_else(|| model("model"));
        let provider = model("provider_id")
            .or_else(|| model("provider"))
            .or_else(|| text(&["default_provider"]));
        let kind = provider.and_then(|id| text(&["providers", id, "type"]));
        let names: Vec<_> = std::iter::once(alias).chain(id).collect();
        let providers: Vec<_> = provider.into_iter().chain(kind).collect();
        policy.model(&names, &providers)
    }

    /// A key supplied by the registry takes precedence over the provider's copy. Checks only
    /// whether declarations conflict or depend on the environment, without reading variable values.
    pub(super) fn credentials(&self, fact: &mut Fact, section: &str, alias: &str) {
        let get = |key: &str| self.effective(&[section, alias, key]).map(|(_, v)| v);
        let text = |key: &str| {
            get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        };
        let oauth = get("oauth").is_some();
        let key = text("api_key").is_some();
        let env = section != "models" && text("api_key_env").is_some();
        let registry = text("registry").filter(|_| section == "providers");
        if let Some(id) = registry {
            if oauth || self.effective(&["provider_registries", id]).is_none() {
                fact.set(State::Invalid, Reason::InvalidDeclaration, None);
            } else {
                self.credentials(fact, "provider_registries", id);
            }
            return;
        }
        let missing = section == "models"
            && get("name")
                .or_else(|| get("model"))
                .and_then(Value::as_str)
                .is_none_or(|s| s.trim().is_empty());
        if missing || key && env || oauth && (key || env) {
            fact.set(State::Invalid, Reason::InvalidDeclaration, None);
        } else if env {
            fact.set(State::Unconfirmed, Reason::RuntimeRequired, None);
        }
    }
}
