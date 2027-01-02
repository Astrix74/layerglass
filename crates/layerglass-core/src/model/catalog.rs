//! The catalog provides English and Chinese names, official documentation links, and brief
//! descriptions for each official kind, along with key groups and hook events. `catalog/kinds.rs`
//! reads the kind table from `catalog/<tool>/kinds.json` for the app interface and a future
//! command-line interface for agents. Search also uses these names to find kinds. See
//! `model/mod.rs` for the attributes on these types.

use serde::{Deserialize, Serialize};

use super::KindId;

/// The same text in English and Simplified Chinese. Both are available and the interface chooses
/// one for its language. Catalog loading rejects unknown keys, so a misspelled key prevents the
/// entire table from loading (see `catalog/kinds.rs`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(deny_unknown_fields)]
pub struct Bilingual {
    pub en: String,
    pub zh: String,
}

/// One fact about a kind and a link to the documentation section that covers it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Fact {
    /// Layerglass's explanation based on the official documentation.
    pub text: Bilingual,
    /// Links to the section in English and Simplified Chinese. Both point to the English page for
    /// Codex because it's the only one available.
    pub link: Bilingual,
}

/// The catalog entry for an official kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct KindInfo {
    pub kind: KindId,
    /// The name used in the official documentation. Chinese names for Claude Code come from its
    /// Simplified Chinese documentation.
    pub name: Bilingual,
    /// Links to the official documentation for this kind in English and Simplified Chinese.
    pub docs: Bilingual,
    /// Brief explanations of when items of this kind take effect and which takes precedence when
    /// names match.
    pub facts: Vec<Fact>,
    /// How to verify this kind in the tool itself.
    pub verify: Option<Fact>,
}

/// A group of settings keys, displayed in catalog order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Topic {
    /// The group ID, such as `model-and-responses`, matching `Setting.topic` and `ConfigKey.topic`
    /// on items.
    pub id: String,
    pub name: Bilingual,
}

/// A hook event and when it occurs. The Hooks tab groups items by event in the order listed in the
/// documentation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct HookEvent {
    /// The event name, such as `PreToolUse`, matching `Hook.event` on the item.
    pub name: String,
    pub sentence: Option<Bilingual>,
}
