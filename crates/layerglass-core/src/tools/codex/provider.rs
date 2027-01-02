//! Identifies the provider that handles Codex requests. First checks `config.toml` for a different
//! provider or a custom URL for the built-in provider (see
//! <https://learn.chatgpt.com/docs/config-file/config-advanced>). Then checks how the user signed
//! in. When credentials are stored in a file, `auth.json` records the sign-in method (see
//! <https://learn.chatgpt.com/docs/auth>).
//!
//! Overview extracts the sign-in method, email address and plan name from the local `auth.json`.
//! The report retains only these summary fields. The email address and plan come from decodable
//! claims in the sign-in token. Layerglass reads them and names plans the same way Codex does (see
//! <https://github.com/openai/codex/blob/cfbdbdcc4a6308425c91e70d30fca332f1bdd530/codex-rs/login/src/token_data.rs>).
//! When the user views the original sign-in file, the detail column reads it one page at a time
//! using a separately registered snapshot ID.

use std::{io::ErrorKind, path::Path};

use super::config::merge::providers::allows;
use super::config::{Effective, Value};
use crate::Roots;
use crate::format::json::{self, Json, Node};
use crate::model::{Cloud, FileState, LoginEvidence, Provider, ProviderIssue};
use crate::sources::text;

/// Maximum number of bytes to parse for the sign-in summary on the provider card.
const MAX_AUTH_BYTES: u64 = 256 * 1024;

/// The built-in provider's ID. Setting `model_provider` to this ID leaves the provider unchanged.
const OPENAI: &str = "openai";

/// The plan appears in the sign-in token under this claim's `chatgpt_plan_type` field.
const AUTH_CLAIMS: &str = "https://api.openai.com/auth";
const PLAN_CLAIM: &str = "chatgpt_plan_type";

/// If the token has no top-level email address, Codex uses the `email` field under this claim.
const PROFILE_CLAIMS: &str = "https://api.openai.com/profile";

/// Checks the configured provider and custom URL first. If neither is set, uses separately
/// identified evidence of a local sign-in.
pub(super) fn detect(
    effective: &Effective,
    login: &LoginEvidence,
) -> Result<Provider, ProviderIssue> {
    if effective.files.requirements_unknown()
        || ["model_provider", "model_providers", "openai_base_url"]
            .into_iter()
            .any(|key| effective.files.config_unreadable_for(key))
    {
        return Err(ProviderIssue::Unreadable);
    }
    // Codex won't start if the administrator restricts providers and the selected provider isn't
    // allowed.
    let chosen = effective
        .resolved()
        .and_then(|config| config.get("model_provider"))
        .and_then(Value::as_str)
        .unwrap_or(OPENAI);
    if effective
        .required()
        .is_some_and(|required| !allows(required, chosen))
    {
        return Err(ProviderIssue::NotAllowed);
    }
    // Check the merged configuration for a provider selection or a custom OpenAI endpoint.
    if let Some(node) = effective.resolved() {
        if let Some(selected) = node.get("model_provider")
            && selected.as_str() != Some(OPENAI)
        {
            return chosen_provider(node).ok_or(ProviderIssue::Unknown);
        }
        // Show the hostname of the custom URL for the built-in provider.
        if let Some(endpoint) = node.get("openai_base_url") {
            return endpoint
                .as_str()
                .and_then(text::host_of_url)
                .map(|host| Provider::Endpoint { host })
                .ok_or(ProviderIssue::Unknown);
        }
    }
    login.fallback_provider()
}

/// Ignores any leftover credentials file as evidence of the current sign-in when the user
/// explicitly selects system or in-memory storage.
pub(super) fn login(
    home: &Path,
    roots: &Roots,
    effective: &Effective,
    credentials: Result<Option<u64>, FileState>,
) -> LoginEvidence {
    if effective.files.requirements_unknown()
        || effective
            .files
            .config_unreadable_for("cli_auth_credentials_store")
    {
        return LoginEvidence::Unreadable;
    }
    if let Some(store) = effective
        .resolved()
        .and_then(|config| config.get("cli_auth_credentials_store"))
    {
        match store.as_str() {
            Some("keyring") => return LoginEvidence::Keyring,
            Some("auto") => return LoginEvidence::Automatic,
            Some("ephemeral") => return LoginEvidence::Temporary,
            Some("file") => {}
            _ => return LoginEvidence::Unknown,
        }
    }
    match credentials {
        Ok(None) => return LoginEvidence::Missing,
        Ok(Some(size)) if size <= MAX_AUTH_BYTES => {}
        _ => return LoginEvidence::Unreadable,
    }
    let path = home.join("auth.json");
    match from_sign_in(&path) {
        Ok((method, email)) => LoginEvidence::Saved {
            method,
            email,
            source: roots.display(&path),
        },
        Err(ProviderIssue::NoRecord) => LoginEvidence::Missing,
        Err(ProviderIssue::Unreadable) => LoginEvidence::Unreadable,
        Err(_) => LoginEvidence::Unknown,
    }
}

/// The provider selected by `model_provider`, present only for a provider other than the built-in
/// one. Bedrock and Vertex have their own IDs (see "Model Providers" in
/// <https://learn.chatgpt.com/docs/config-file/config-sample>). Other providers use the hostname
/// from their `base_url` in `model_providers`, or their ID if no URL is set.
fn chosen_provider(config: &Value) -> Option<Provider> {
    // An omitted `model_provider` leaves the provider unchanged.
    let value = config.get("model_provider")?;
    let chosen = value.as_str()?;
    match chosen {
        OPENAI => None,
        "amazon-bedrock" | "amazon-bedrock-runtime" => Some(Provider::Cloud {
            cloud: Cloud::Bedrock,
        }),
        "gcp" => Some(Provider::Cloud {
            cloud: Cloud::Vertex,
        }),
        _ => {
            let endpoint = config
                .get("model_providers")
                .and_then(|p| p.get(chosen))
                .and_then(|p| p.get("base_url"));
            let label = match endpoint {
                Some(endpoint) => endpoint.as_str().and_then(text::host_of_url),
                None => value
                    .text()
                    .filter(|label| label == chosen && safe_label(label)),
            }?;
            Some(Provider::Endpoint { host: label })
        }
    }
}

/// Only standalone names that pass the secret check reach Overview. The core uses raw setting
/// values only for internal lookups.
fn safe_label(value: &str) -> bool {
    !value.is_empty() && crate::redact::secrets(value, None, false).is_empty()
}

/// Reads the sign-in method from `auth.json`. The `chatgpt` method uses a ChatGPT subscription and
/// includes the email address and plan name. The `apikey` method uses an API key. `path` points to
/// `auth.json`. The summary indicates whether the file is missing or unreadable or the sign-in
/// method is unknown. Bypasses `Builder` to keep credentials out of the report.
fn from_sign_in(path: &Path) -> Result<(Provider, Option<String>), ProviderIssue> {
    // The native credential summary and viewer both read the named credential file directly. Don't
    // treat a symbolic link's target as the account.
    if crate::fs::disk::is_link(path) {
        return Err(ProviderIssue::Unreadable);
    }
    let bytes = crate::fs::read_scope::read_local_file_with_limit(path, MAX_AUTH_BYTES).map_err(
        |error| {
            if error.kind() == ErrorKind::NotFound {
                ProviderIssue::NoRecord
            } else {
                ProviderIssue::Unreadable
            }
        },
    )?;
    let raw = String::from_utf8(bytes).map_err(|_| ProviderIssue::Unreadable)?;
    let auth = json::parse(&raw).map_err(|_| ProviderIssue::Unreadable)?;
    let account = || {
        let claims = claims(&auth);
        let plan = claims.as_ref().and_then(plan_name);
        (
            Provider::AccountRecord { plan },
            claims.as_ref().and_then(email),
        )
    };
    if let Some(mode) = auth
        .get("auth_mode")
        .filter(|value| !matches!(value.value, Json::Null))
    {
        return match mode.as_str() {
            Some("chatgpt") => Ok(account()),
            Some("apikey") => Ok((Provider::ApiKey, None)),
            _ => Err(ProviderIssue::Unknown),
        };
    }
    // Older records lack `auth_mode`. Follow Codex's credential precedence and leave the method
    // unknown without positive evidence.
    if [
        "personal_access_token",
        "bedrock_api_key",
        "bedrock_access_keys",
    ]
    .iter()
    .any(|key| {
        auth.get(key)
            .is_some_and(|value| !matches!(value.value, Json::Null))
    }) {
        return Err(ProviderIssue::Unknown);
    }
    let nonempty = |value: &Node| value.as_str().is_some_and(|text| !text.trim().is_empty());
    if let Some(key) = auth
        .get("OPENAI_API_KEY")
        .filter(|value| !matches!(value.value, Json::Null))
    {
        return nonempty(key)
            .then_some((Provider::ApiKey, None))
            .ok_or(ProviderIssue::Unknown);
    }
    if auth.get("tokens").is_some_and(|tokens| {
        ["id_token", "access_token"]
            .iter()
            .any(|key| tokens.get(key).is_some_and(nonempty))
    }) {
        return Ok(account());
    }
    Err(ProviderIssue::Unknown)
}

/// Claims in the sign-in token (`tokens.id_token`) in `auth.json`. The token has three parts
/// separated by `.`. The middle part is base64-encoded JSON anyone can read. Decodes only that part
/// without verifying the signature.
fn claims(auth: &Node) -> Option<Node> {
    let token = auth.get("tokens")?.get("id_token")?.as_str()?;
    let payload = String::from_utf8(from_base64url(token.split('.').nth(1)?)?).ok()?;
    json::parse(&payload).ok()
}

/// The email address used to sign in.
fn email(claims: &Node) -> Option<String> {
    let nested = || claims.get(PROFILE_CLAIMS)?.get("email");
    LoginEvidence::email(claims.get("email").or_else(nested)?.as_str())
}

/// The plan name from Codex's `display_name`. Billing variants of Business and Enterprise share a
/// single name for each plan. Omits unknown values to avoid displaying internal IDs as names.
/// <https://github.com/openai/codex/blob/cfbdbdcc4a6308425c91e70d30fca332f1bdd530/codex-rs/protocol/src/auth.rs>
fn plan_name(claims: &Node) -> Option<String> {
    let plan = claims.get(AUTH_CLAIMS)?.get(PLAN_CLAIM)?.as_str()?;
    let name = match plan.to_ascii_lowercase().as_str() {
        "free" => "Free",
        "go" => "Go",
        "plus" => "Plus",
        "prolite" => "Pro",
        "pro" => "Pro (More)",
        "promax" => "Pro (Max)",
        "team" => "Team",
        "self_serve_business_prolite" | "self_serve_business_usage_based" | "business" => {
            "Business"
        }
        "enterprise"
        | "hc"
        | "hc_consumption"
        | "ent26"
        | "law"
        | "finserv"
        | "enterprise_cbp_automation"
        | "enterprise_cbp_usage_based" => "Enterprise",
        "edu" | "education" => "Edu",
        "edu_plus" => "Edu Plus",
        "edu_pro" => "Edu Pro",
        "sci" => "Academic Researchers",
        "sci_plus" => "Academic Researchers Plus",
        _ => return None,
    };
    Some(format!("ChatGPT {name}"))
}

/// Decodes base64url text with `-` and `_`. Also accepts standard base64 characters `+` and `/`,
/// skips `=` wherever it occurs, and returns `None` for other characters. The standard library has
/// no base64 decoder, so a local implementation avoids an extra dependency.
fn from_base64url(text: &str) -> Option<Vec<u8>> {
    // Each group of 4 characters yields 3 bytes. Reserve that much space up front.
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    // Accumulate bits until they form a byte. The left shift discards high bits we no longer need.
    let mut bits = 0u32;
    // The number of unread bits in `bits`.
    let mut count = 0;
    for c in text.bytes().filter(|c| *c != b'=') {
        // Each character represents 6 bits.
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return None,
        };
        bits = (bits << 6) | u32::from(value);
        count += 6;
        // Extract a byte once 8 bits are available.
        if count >= 8 {
            count -= 8;
            out.push(((bits >> count) & 0xff) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
#[path = "../../../tests/unit/tools/codex/provider.rs"]
mod tests;
