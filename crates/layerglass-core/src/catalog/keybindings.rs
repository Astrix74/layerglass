//! The keyboard shortcut catalog provides a one-sentence description in English and Chinese for
//! each context and action on the official shortcuts page.
//!
//! The build embeds all of `catalog/claude-code/keybindings.json`. `pnpm catalog:update` updates
//! contexts and actions from the official documentation. Layerglass supplies its own descriptions.
//! The Settings tab groups shortcuts by context and shows these descriptions beside each context
//! and each row's action. They also appear at the end of each line in the full `keybindings.json`
//! view. The app API and a future CLI share this single catalog.
//!
//! The official documentation is at <https://code.claude.com/docs/en/keybindings>.

use std::collections::HashMap;
use std::sync::LazyLock;

use serde::Deserialize;

use super::kinds::link;
use crate::model::Bilingual;

/// The structure of `keybindings.json`, with field names matching the file.
#[derive(Deserialize)]
struct File {
    /// The shortcuts page URL with `{lang}` as the language segment.
    docs: String,
    contexts: Vec<Context>,
    actions: Vec<Action>,
}

/// A context in the file, such as `Chat`.
#[derive(Deserialize)]
struct Context {
    /// The context name as written in `context` in `keybindings.json`.
    name: String,
    en: String,
    zh: String,
}

/// An action in the file, such as `chat:submit`.
#[derive(Deserialize)]
struct Action {
    /// The action name matching the value bound to a key in `keybindings.json`.
    action: String,
    en: String,
    zh: String,
}

/// The parsed catalog.
#[derive(Default)]
struct Catalog {
    /// The shortcuts page URL with `{lang}` as the language segment.
    docs: String,
    contexts: HashMap<String, Bilingual>,
    actions: HashMap<String, Bilingual>,
}

/// Parses the catalog on first use and reuses it thereafter. `include_str!` embeds the file at
/// compile time, so runtime access requires no disk reads. Falls back to an empty catalog if
/// parsing fails. Shortcuts lose their descriptions but the app keeps running. Unit tests check
/// that the catalog parses.
static KEYBINDINGS: LazyLock<Catalog> = LazyLock::new(|| {
    read(include_str!("../../catalog/claude-code/keybindings.json")).unwrap_or_default()
});

/// Returns the description of a context listed on the shortcuts page, such as "The box where you
/// type prompts" for `Chat`. Returns `None` for an undocumented context.
pub fn context_sentence(name: &str) -> Option<&'static Bilingual> {
    KEYBINDINGS.contexts.get(name)
}

/// Returns the description of an action listed on the shortcuts page, such as "Send the prompt" for
/// `chat:submit`. Returns `None` for an unlisted action, for example when a key is bound to a
/// command.
pub fn action_sentence(action: &str) -> Option<&'static Bilingual> {
    KEYBINDINGS.actions.get(action)
}

/// Returns links to the English and Simplified Chinese shortcuts pages. The documentation button in
/// the shortcut detail pane opens the corresponding page. Returns `None` if the catalog can't be
/// read.
pub(crate) fn docs() -> Option<Bilingual> {
    (!KEYBINDINGS.docs.is_empty()).then(|| link(&KEYBINDINGS.docs))
}

/// Parses the text of `keybindings.json` into a catalog. Returns `None` for an invalid format.
fn read(text: &str) -> Option<Catalog> {
    let file: File = serde_json::from_str(text).ok()?;
    // Combine the English and Chinese text for one entry into a single `Bilingual`.
    let both = |en: String, zh: String| Bilingual { en, zh };
    Some(Catalog {
        docs: file.docs,
        contexts: file
            .contexts
            .into_iter()
            .map(|c| (c.name, both(c.en, c.zh)))
            .collect(),
        actions: file
            .actions
            .into_iter()
            .map(|a| (a.action, both(a.en, a.zh)))
            .collect(),
    })
}

#[cfg(test)]
#[path = "../../tests/unit/catalog/keybindings.rs"]
mod tests;
