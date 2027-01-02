//! Checks links to official documentation. Swift opens a link only after the UI verifies it here.
//! The app API only answers yes or no because it never starts programs, and opening a browser would
//! start one.

/// These Claude Code and Codex documentation prefixes allow any page below them. Other URLs must
/// match a registered link.
const DOCS: [&str; 2] = [
    "https://code.claude.com/docs/",
    "https://learn.chatgpt.com/docs/",
];

/// Returns whether the URL points to official documentation. Accepts only pages under the Claude
/// Code or Codex documentation sites and pages registered for other tools.
#[uniffi::export]
pub fn is_docs_link(url: String) -> bool {
    DOCS.iter().any(|docs| url.starts_with(docs)) || layerglass_core::is_registered_docs(&url)
}
