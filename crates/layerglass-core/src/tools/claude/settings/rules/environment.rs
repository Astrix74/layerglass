//! Merges managed `env` settings by variable and keeps credential-related groups together. See
//! <https://code.claude.com/docs/en/server-managed-settings#per-key-exceptions-across-managed-sources>.

use super::Value;
use std::collections::HashSet;

/// Selects credential-related variables according to the highest-priority policy source. Each other
/// variable comes from the highest-priority source that sets it.
pub(super) fn merge<'a>(result: &mut Value<'a>, sources: &[Value<'a>], selected: &Value<'a>) {
    let Some((first, template)) = sources
        .iter()
        .find_map(|source| source.get("env").map(|env| (source, env)))
    else {
        return;
    };
    let mut env = template.clone();
    env.members.clear();
    env.original = false;
    let mut seen = HashSet::new();
    let mut telemetry_claimed = false;
    for source in sources {
        let selected = source.document.managed == selected.document.managed;
        let helper = source
            .get("otelHeadersHelper")
            .and_then(Value::text)
            .is_some_and(|text| !text.trim().is_empty());
        let Some(written) = source.get("env") else {
            telemetry_claimed |= helper;
            continue;
        };
        let mut claims_telemetry = helper;
        for member in &written.members {
            let name = member.written.name.to_ascii_uppercase();
            let telemetry = is_telemetry(&name);
            if telemetry
                && (telemetry_claimed
                    || (!selected && helper)
                    || member
                        .value
                        .text()
                        .is_some_and(|text| text.trim().is_empty()))
            {
                continue;
            }
            if !selected && paired_with_helper(source, &name) {
                continue;
            }
            if seen.insert(name) {
                if env.members.is_empty() {
                    // The original template may contain only variables that were filtered out.
                    // Point the whole table to the first source that actually contributes a value.
                    env.document = written.document;
                    env.node = written.node;
                    env.managed_sources = 0;
                }
                env.managed_sources |= member.value.managed_sources;
                env.members.push(member.clone());
                claims_telemetry |= telemetry;
            }
        }
        telemetry_claimed |= claims_telemetry;
    }
    result.replace(&["env"], &env, first);
}

/// These variables form a group so one source's export endpoint can't be paired with another
/// source's credentials.
fn is_telemetry(name: &str) -> bool {
    name.starts_with("OTEL_EXPORTER_OTLP_")
        || name.starts_with("ANT_OTEL_EXPORTER_OTLP_")
        || name.starts_with("OTEL_LOG_")
        || matches!(
            name,
            "OTEL_LOGS_EXPORTER"
                | "ANT_OTEL_LOGS_EXPORTER"
                | "ENABLE_BETA_TRACING_DETAILED"
                | "BETA_TRACING_ENDPOINT"
        )
}

/// Routing variables paired with each credential helper. The full list was also checked against the
/// reader in the installed version of Claude Code 2.1.322.
fn paired_with_helper(source: &Value<'_>, name: &str) -> bool {
    let helper = |key| {
        source
            .get(key)
            .and_then(Value::text)
            .is_some_and(|text| !text.trim().is_empty())
    };
    (helper("apiKeyHelper")
        && matches!(
            name,
            "ANTHROPIC_BASE_URL" | "_CLAUDE_CODE_ASSUME_FIRST_PARTY_BASE_URL"
        ))
        || ((helper("awsAuthRefresh") || helper("awsCredentialExport"))
            && matches!(
                name,
                "CLAUDE_CODE_USE_BEDROCK"
                    | "CLAUDE_CODE_USE_ANTHROPIC_AWS"
                    | "CLAUDE_CODE_USE_MANTLE"
                    | "ANTHROPIC_BEDROCK_BASE_URL"
                    | "ANTHROPIC_AWS_BASE_URL"
                    | "ANTHROPIC_BEDROCK_MANTLE_BASE_URL"
            ))
        || (helper("gcpAuthRefresh")
            && matches!(
                name,
                "CLAUDE_CODE_USE_VERTEX"
                    | "CLAUDE_CODE_USE_ANTHROPIC_GOOGLE_CLOUD"
                    | "ANTHROPIC_VERTEX_BASE_URL"
                    | "ANTHROPIC_GOOGLE_CLOUD_BASE_URL"
            ))
}
