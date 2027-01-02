//! A scan supplies only the selected client's own CLI version to Codex rules and the tool heading.
use crate::{Roots, model::ToolInstallation, sources::npm_globals, sources::versions};

/// The desktop app reads configuration with its bundled CLI, so that CLI's version determines which
/// rules apply. The app's own version appears only in the client picker. If the bundled version is
/// unknown, the reader never substitutes a Homebrew or npm version from the same machine.
pub(super) fn version(roots: &Roots, evidence: &ToolInstallation) -> Option<String> {
    if let Some(client) = evidence.clients.first() {
        return if client.desktop {
            client.cli_version.clone()
        } else {
            client.version.clone()
        };
    }
    // Versions with build tags that require masking stay out of the client list. Preserve the
    // original installation evidence and allow only sanitized results in discovery notices and
    // reports. Once a client is selected, don't fall back to another installation.
    versions::from_homebrew(roots, &["codex"])
        .or_else(|| npm_globals::version(roots, "@openai/codex"))
        .as_deref()
        .map(crate::redact::mask)
}
