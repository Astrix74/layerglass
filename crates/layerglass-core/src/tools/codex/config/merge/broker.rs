//! The credential broker uses only configuration and managed requirements available before the
//! project loads. See
//! <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/loader/mod.rs#L1152-L1190>.
use super::Value;
use crate::format::json::Json;

/// A project can change the network proxy switch only when `enabled` is `None`. A resolved broker
/// state locks that switch even when the broker is off.
#[derive(Clone)]
pub(in crate::tools::codex::config) struct Broker {
    enabled: Option<bool>,
    variables: Vec<String>,
}

impl Broker {
    /// Determines the broker state from trusted configuration and requirements and collects the
    /// names of environment variables providers reference.
    pub(in crate::tools::codex::config) fn read(
        config: Option<&Value>,
        required: Option<&Value>,
    ) -> Self {
        let features = config.and_then(|c| c.get("features"));
        let proxy = features.and_then(|f| f.get("network_proxy"));
        let masking = required
            .and_then(|r| r.at(&["features", "credential_masking"])?.boolean())
            .or_else(|| features?.get("credential_masking")?.boolean())
            .unwrap_or(false);
        let configured = proxy.and_then(|p| p.get("credential_broker")?.boolean()) == Some(true);
        let enabled = (masking || configured).then(|| {
            let network = required
                .and_then(|r| r.at(&["features", "network_proxy"])?.boolean())
                .or_else(|| proxy?.get("enabled")?.boolean())
                .unwrap_or(false);
            (masking || network)
                && required.and_then(|r| r.at(&["network_proxy", "enabled"])?.boolean())
                    != Some(false)
        });
        let mut variables = Vec::new();
        if let Some(credentials) = proxy.and_then(|p| p.get("credentials"))
            && credentials.node.members().is_some()
        {
            for provider in &credentials.children {
                if let Some(env) = provider.get("env")
                    && let Json::Array(values) = &env.node.value
                {
                    variables.extend(values.iter().filter_map(|v| v.as_str().map(str::to_owned)));
                }
                if let Some(name) = provider.get("url_prefix_from_env").and_then(Value::as_str) {
                    variables.push(name.to_owned());
                }
            }
        }
        Self { enabled, variables }
    }

    /// Locks the network proxy switch when the broker state is known. An active broker also
    /// protects shell settings and provider environment variables.
    pub(super) fn excludes(
        &self,
        names: &[&str],
        node: Option<&crate::format::json::Node>,
    ) -> bool {
        match names {
            ["features", "network_proxy"] => {
                self.enabled.is_some() && node.is_some_and(|v| matches!(v.value, Json::Bool(_)))
            }
            ["features", "network_proxy", "enabled"] => self.enabled.is_some(),
            ["features", "shell_snapshot"]
            | ["shell_environment_policy", "experimental_use_profile"] => {
                self.enabled == Some(true)
            }
            ["shell_environment_policy", "set", name] => {
                self.enabled == Some(true) && self.protected(name)
            }
            _ => false,
        }
    }

    /// Shell startup variable names are always case-insensitive. Provider variable names are
    /// case-insensitive only on Windows.
    fn protected(&self, name: &str) -> bool {
        const BUILTIN: &[&str] = &[
            "GH_TOKEN",
            "GITHUB_TOKEN",
            "GH_ENTERPRISE_TOKEN",
            "GITHUB_ENTERPRISE_TOKEN",
            "GH_HOST",
            "OPENAI_API_KEY",
            "OPENAI_BASE_URL",
        ];
        name.eq_ignore_ascii_case("ZDOTDIR")
            || name.eq_ignore_ascii_case("BASH_ENV")
            || BUILTIN
                .iter()
                .copied()
                .chain(self.variables.iter().map(String::as_str))
                .any(|key| key == name || cfg!(windows) && key.eq_ignore_ascii_case(name))
    }
}
