//! Uses the setup's files to identify which provider handles its requests.
//!
//! Claude Code checks credentials in a fixed order (see "Authentication precedence" in
//! authentication). Cloud platforms come first, followed by bearer tokens, API keys,
//! `apiKeyHelper`, and finally subscription sign-in. This reader uses settings, global
//! configuration and credential file metadata. Variables exported only in the shell are invisible
//! here.
//!
//! The `setup` function in `tools/claude/mod.rs` calls `detect` and stores the result in
//! `Setup.provider`. Overview and the tool page display it as the provider name.
//!
//! See "Authentication precedence" in <https://code.claude.com/docs/en/authentication>.

use std::collections::HashMap;
use std::path::Path;

use super::settings::{Effective, Files};
use crate::Roots;
use crate::format::json::{Json, Node};
use crate::model::{Cloud, FileState, LoginEvidence, Provider, ProviderIssue};
use crate::reading::Builder;
use crate::sources::text;

/// Identifies the provider from effective settings and the registered global file.
///
/// Merges `env` from personal and managed settings first. Checks for an enabled cloud platform
/// (Bedrock, Vertex, or Foundry), then the host in `ANTHROPIC_BASE_URL`. Treats
/// `ANTHROPIC_AUTH_TOKEN`, `ANTHROPIC_API_KEY`, or `apiKeyHelper` as API key authentication.
/// Otherwise uses the account in the sign-in record.
pub(crate) fn detect(
    b: &Builder,
    files: &Files,
    effective: &Effective,
    login: &LoginEvidence,
) -> Result<Provider, ProviderIssue> {
    // If a source in the merge is damaged, neither lower-priority settings nor account records can
    // establish the final provider.
    if files.has_unreadable_source(b) {
        return Err(ProviderIssue::Unreadable);
    }
    let env: HashMap<String, String> = effective
        .get(&["env"])
        .into_iter()
        .flat_map(|value| &value.members)
        .filter_map(|member| {
            scalar(member.value.node).map(|value| (member.written.name.clone(), value))
        })
        .collect();
    let helper = effective
        .text("apiKeyHelper")
        .is_some_and(|command| !command.trim().is_empty());
    // Check whether a switch variable is on.
    let on = |name: &str| env.get(name).is_some_and(|v| truthy(v));
    for (name, cloud) in [
        ("CLAUDE_CODE_USE_BEDROCK", Cloud::Bedrock),
        ("CLAUDE_CODE_USE_VERTEX", Cloud::Vertex),
        ("CLAUDE_CODE_USE_FOUNDRY", Cloud::Foundry),
    ] {
        if on(name) {
            return Ok(Provider::Cloud { cloud });
        }
    }
    if let Some(url) = env
        .get("ANTHROPIC_BASE_URL")
        .filter(|url| !url.trim().is_empty())
    {
        return text::host_of_url(url)
            .map(|host| Provider::Endpoint { host })
            .ok_or(ProviderIssue::Unknown);
    }
    // Ignore empty values because they're often used to clear variables.
    let set = |name: &str| env.get(name).is_some_and(|v| !v.trim().is_empty());
    if helper || set("ANTHROPIC_AUTH_TOKEN") || set("ANTHROPIC_API_KEY") {
        return Ok(Provider::ApiKey);
    }
    login.fallback_provider()
}

/// Reads the sign-in email and plan from the registered global file. Reads only metadata for
/// credential files.
///
/// Claude Code writes account details to `oauthAccount` in `~/.claude.json` after sign-in. The
/// fields are undocumented. The structure comes from a file written locally by 2.1.358.
pub(super) fn login(
    b: &Builder,
    roots: &Roots,
    files: &Files,
    global: &Path,
    credentials: Result<Option<u64>, FileState>,
) -> LoginEvidence {
    let fallback = match credentials {
        Ok(None | Some(0)) => LoginEvidence::Missing,
        Ok(Some(_)) => LoginEvidence::CredentialsFile,
        Err(_) => LoginEvidence::Unreadable,
    };
    let Some(id) = files.global.as_deref() else {
        return if crate::fs::paths::missing(global) {
            fallback
        } else {
            LoginEvidence::Unreadable
        };
    };
    let Some(document) = b
        .loaded(id)
        .and_then(|loaded| loaded.node())
        .filter(|document| document.members().is_some())
    else {
        return LoginEvidence::Unreadable;
    };
    let Some(account) = document
        .get("oauthAccount")
        .filter(|account| !matches!(account.value, Json::Null))
    else {
        return fallback;
    };
    let identified = account
        .get("accountUuid")
        .and_then(Node::as_str)
        .is_some_and(|id| !id.trim().is_empty());
    let plan = plan_name(account);
    let email = LoginEvidence::email(account.get("emailAddress").and_then(Node::as_str));
    if identified || plan.is_some() || email.is_some() {
        LoginEvidence::Saved {
            method: Provider::AccountRecord { plan },
            email,
            source: roots.display(global),
        }
    } else if fallback == LoginEvidence::Missing {
        LoginEvidence::Unknown
    } else {
        fallback
    }
}

/// The plan in the account details. Max has two tiers, identified by the suffix of the rate limit
/// tier, as in `default_claude_max_20x`.
fn plan_name(account: &Node) -> Option<String> {
    let name = match account.get("organizationType")?.as_str()? {
        "claude_free" => "Claude Free",
        "claude_pro" => "Claude Pro",
        "claude_team" => "Claude Team",
        "claude_enterprise" => "Claude Enterprise",
        "claude_max" => {
            let tier = account
                .get("organizationRateLimitTier")
                .and_then(Node::as_str)
                .and_then(|tier| tier.rsplit('_').next())
                .filter(|tier| matches!(*tier, "5x" | "20x"));
            return Some(tier.map_or("Claude Max".to_owned(), |t| format!("Claude Max {t}")));
        }
        _ => return None,
    };
    Some(name.to_owned())
}

/// Returns the text of a string, number, or boolean in `env`. Objects, lists, and `null` yield
/// `None`.
fn scalar(node: &Node) -> Option<String> {
    match &node.value {
        Json::String(s) => Some(s.clone()),
        Json::Number(n) => Some(n.clone()),
        Json::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// Whether a switch variable counts as enabled. Assumes all values except an empty string, `0`, and
/// `false` enable it. The documentation gives only `=1` as an example.
fn truthy(value: &str) -> bool {
    let v = value.trim();
    !(v.is_empty() || v == "0" || v.eq_ignore_ascii_case("false"))
}

#[cfg(test)]
#[path = "../../../tests/unit/tools/claude/provider.rs"]
mod tests;
