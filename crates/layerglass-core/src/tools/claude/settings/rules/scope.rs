//! Filters values by the file scopes in the official settings table and checks directory trust for
//! keys that grant access. Filtering affects only the effective settings tree. The original file's
//! settings list still shows the keys.

use super::{Document, repository};
use crate::format::json::Node;
use crate::model::{Scope, SettingTrust, Source};
use crate::tools::claude::texts::SETTINGS;

/// Keys that expand permissions, approve project MCP servers, or register plugin marketplaces must
/// meet this settings file's trust requirements. Denials and tighter restrictions still count.
pub(crate) fn requires_trust(path: &[&str]) -> bool {
    matches!(
        path,
        ["permissions", "allow" | "additionalDirectories"]
            | ["enableAllProjectMcpServers" | "enabledMcpjsonServers" | "extraKnownMarketplaces"]
    )
}

/// Checks whether this node participates in settings resolution. Unknown keys retain their original
/// values. Known keys follow the scopes in the catalog.
pub(super) fn counts(document: Document<'_>, node: &Node, path: &[&str]) -> bool {
    if document.legacy
        && let [key] = path
        && !super::super::keys::LEGACY.contains(key)
    {
        return false;
    }
    if document.source == Source::Managed && matches!(node.value, crate::format::json::Json::Null) {
        return false;
    }
    let scope = match document.source {
        Source::Managed => Scope::Managed,
        Source::Project => Scope::Project,
        Source::Local => Scope::Local,
        _ => Scope::User,
    };
    let project = matches!(document.source, Source::Project | Source::Local);
    let decided = project.then(|| repository::counts(path, node)).flatten();
    if decided == Some(false) {
        return false;
    }
    if decided.is_none()
        && SETTINGS
            .find(path)
            .is_some_and(|key| !key.scope.contains(&scope))
    {
        return false;
    }
    if project && document.trust != SettingTrust::Satisfied && requires_trust(path) {
        return false;
    }
    if project && !document.covered && path == ["autoMemoryDirectory"] {
        return false;
    }
    match path {
        // Administrators can only disable Code Mode. A managed setting that enables it has no
        // effect.
        ["env", CODE_MODE] if document.source == Source::Managed => node.as_str() == Some("0"),
        ["env", name] => env_counts(name, node.as_str(), project),
        _ => true,
    }
}

/// Checks whether this list entry in the current file participates in resolution. Only a few
/// repository lists filter individual entries.
pub(super) fn item_counts(document: Document<'_>, node: &Node, path: &[&str]) -> bool {
    !matches!(document.source, Source::Project | Source::Local)
        || repository::item_counts(path, node)
}

/// Returns the mode for a sandbox credential entry, either `deny` or `mask`.
pub(super) fn mode(entry: &Node) -> Option<&str> {
    entry.get("mode")?.as_str()
}

/// The variable that enables Code Mode. Only user settings can enable it.
const CODE_MODE: &str = "CLAUDE_CODE_EXPERIMENTAL_CODE_MODE";

/// Variables documented as exclusive to the launch environment. No settings file can change them.
const LAUNCH_ONLY: &[&str] = &[
    "CLAUDE_CODE_REMOTE",
    "CLAUDE_CODE_ACCOUNT_UUID",
    "CLAUDE_CODE_MESSAGING_SOCKET",
    "CLAUDE_CODE_MESSAGING_TOKEN",
    "CLAUDE_CODE_PROJECT_DIR_NAME",
    "CLAUDE_CODE_RESTRICTED",
    "CLAUDE_CODE_ATTRIBUTION_PROJECT",
    "CLAUDE_CODE_DISABLE_POWERSHELL_CMD_RM_DENY",
    "CLAUDE_CODE_DISABLE_DANGEROUS_RM_TIMEOUT",
    "CLAUDE_CODE_DISABLE_SUBSTITUTION_RM_PROMPT",
    "CLAUDE_CODE_DISABLE_INLINE_SHELL_RM_PROMPT",
    "CLAUDE_CODE_STRICT_INLINE_SHELL_RM_PROMPT",
    "CLAUDE_CODE_DISABLE_MOUNTED_DRIVE_RM_PROMPT",
    "CLAUDE_CODE_DISABLE_ULTRAREVIEW_TRUST_CHECK",
    "CLAUDE_CODE_DISABLE_UNCHECKED_ACTIONS_ERROR",
    "CLAUDE_CODE_EVEN_MORE_DANGEROUSLY_SKIP_PERMISSIONS",
    "CLAUDE_CODE_WARN_DISK_FREE_GIB",
    "CLAUDE_CODE_WARN_MEMORY_FREE_GIB",
];

/// Variables for local directories, identity, launch behavior, and content export that project
/// files can't control.
const PERSONAL_ONLY: &[&str] = &[
    "HOME",
    "TMPDIR",
    "TMP",
    "TEMP",
    "CLAUDE_CONFIG_DIR",
    "CLAUDE_CODE_TMPDIR",
    "SYSTEMROOT",
    "COMSPEC",
    "PROGRAMDATA",
    "LOCALAPPDATA",
    "PATHEXT",
    "PSMODULEPATH",
    "OTEL_LOG_RAW_API_BODIES",
    "ENABLE_BETA_TRACING_DETAILED",
    "BETA_TRACING_ENDPOINT",
    "CLAUDE_CODE_ENABLE_TELEMETRY",
    "CLAUDE_CODE_ENHANCED_TELEMETRY_BETA",
    "ENABLE_ENHANCED_TELEMETRY_BETA",
    "OTEL_LOG_ASSISTANT_RESPONSES",
    "OTEL_EXPORTER_PROMETHEUS_HOST",
    "OTEL_EXPORTER_PROMETHEUS_PORT",
    "OTEL_RESOURCE_INCLUDE_HOST",
    "CLAUDE_CODE_PROCESS_WRAPPER",
    "CLAUDE_CODE_SYNC_SKILLS",
    "CLAUDE_CODE_SYNC_PLUGINS",
    "CLAUDE_CODE_PLUGIN_CACHE_DIR",
    "CLAUDE_CODE_PLUGIN_SEED_DIR",
    "CLAUDE_CODE_OAUTH_TOKEN",
    "CLAUDE_CODE_OAUTH_REFRESH_TOKEN",
    "CLAUDE_CODE_OAUTH_SCOPES",
    "CLAUDE_AX_SCREEN_READER",
    "CLAUDE_CODE_USER_DIALOG_TIMEOUT_MS",
    "CLAUDE_CODE_DISABLE_ATTACHMENTS",
    "CLAUDE_CODE_DISABLE_FILE_MENTIONS",
    CODE_MODE,
];

/// Determines which files can set each `env` variable. The exceptions that let projects disable
/// telemetry also come from the `env` entry in settings-reference.
fn env_counts(name: &str, value: Option<&str>, project: bool) -> bool {
    if LAUNCH_ONLY.contains(&name) {
        return false;
    }
    if !project {
        return true;
    }
    if matches!(
        name,
        "OTEL_LOGS_EXPORTER" | "OTEL_METRICS_EXPORTER" | "OTEL_TRACES_EXPORTER"
    ) {
        return value == Some("none");
    }
    if matches!(
        name,
        "OTEL_LOG_USER_PROMPTS" | "OTEL_LOG_TOOL_CONTENT" | "OTEL_LOG_TOOL_DETAILS"
    ) {
        return value.is_some_and(|text| {
            matches!(
                text.to_ascii_lowercase().as_str(),
                "0" | "false" | "off" | "no"
            )
        });
    }
    let upper = name.to_ascii_uppercase();
    let exports_content = upper.starts_with("OTEL_EXPORTER_OTLP_")
        && [
            "_ENDPOINT",
            "_HEADERS",
            "_PROTOCOL",
            "_CERTIFICATE",
            "_CLIENT_KEY",
            "_INSECURE",
        ]
        .iter()
        .any(|suffix| upper.ends_with(suffix));
    let personal = PERSONAL_ONLY.contains(&upper.as_str())
        || upper.starts_with("XDG_")
        || upper.starts_with("PROGRAMFILES")
        || upper.starts_with("CLAUDE_AX_")
        || exports_content;
    !personal
}
