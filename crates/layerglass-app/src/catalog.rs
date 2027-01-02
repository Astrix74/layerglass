//! The catalog gives Swift the name, documentation link, and description for each kind. It supplies
//! tool names, the documentation page for the "Source files" tab, and the destination of the
//! documentation button in the detail column. It also provides one-sentence descriptions of
//! settings keys and Codex configuration keys, groups for settings and configuration files,
//! descriptions of shortcut contexts and actions, descriptions of item fields, and the order of
//! hook events. The catalog lives in the core's `catalog/` directory. This layer copies the
//! borrowed data for Swift because UniFFI can return only owned values.

use layerglass_core::model::{
    Bilingual, ConfigDomain, FieldOwner, HookEvent, Item, KindId, KindInfo, ToolId, Topic,
};
use layerglass_core::{CheckedPlace, KindPlace};

/// Looks up a name, documentation link, and description by tool and kind.
#[uniffi::export]
pub fn kind_info(tool: ToolId, kind: KindId) -> Option<KindInfo> {
    layerglass_core::kind_info(tool, kind).cloned()
}

/// Tools available for display at launch, in scan order. The current discovery results separately
/// report installation status.
#[uniffi::export]
pub fn supported_tools() -> Vec<ToolId> {
    ToolId::supported().collect()
}

/// The official documentation page for a tool's "Source files" tab, with one link each for English
/// and Simplified Chinese.
#[uniffi::export]
pub fn all_files_docs(tool: ToolId) -> Option<Bilingual> {
    layerglass_core::all_files_docs(tool)
}

/// A stable string shared by preferences and native accessibility IDs.
#[uniffi::export]
pub fn tool_key(tool: ToolId) -> String {
    tool.into()
}

/// The tool's name, such as `Claude Code`. The product name is the same in both languages.
#[uniffi::export]
pub fn tool_name(tool: ToolId) -> String {
    layerglass_core::tool_name(tool).to_owned()
}

/// The usual location for a tool's configuration of this kind, used as a hint when the kind is
/// empty. `in_project` selects the project or personal location. Returns `None` if the tool lists
/// no location for that kind and scope.
#[uniffi::export]
pub fn kind_place(tool: ToolId, kind: KindId, in_project: bool) -> Option<KindPlace> {
    layerglass_core::kind_place(tool, kind, in_project)
}

/// The configuration directories and installation methods checked to determine whether a tool is
/// installed. Shown to the user when the tool isn't found.
#[uniffi::export]
pub fn checked_places(tool: ToolId) -> Vec<CheckedPlace> {
    layerglass_core::checked_places(tool)
}

/// Looks up a setting's description by tool, settings file type, and spelling in the documentation.
#[uniffi::export]
pub fn setting_sentence(tool: ToolId, domain: ConfigDomain, written: String) -> Option<Bilingual> {
    layerglass_core::setting_sentence(tool, domain, &written).cloned()
}

/// Lists the tool's settings groups in registration order.
#[uniffi::export]
pub fn setting_topics(tool: ToolId) -> Vec<Topic> {
    layerglass_core::setting_topics(tool)
}

/// The keyboard shortcuts page's description of a context such as `Chat`, or `None` if the
/// documentation doesn't list the context.
#[uniffi::export]
pub fn keybinding_context(name: String) -> Option<Bilingual> {
    layerglass_core::keybinding_context(&name).cloned()
}

/// The keyboard shortcuts page's description of an action such as `chat:submit`, or `None` if the
/// action isn't documented, as when a shortcut runs a command.
#[uniffi::export]
pub fn keybinding_action(action: String) -> Option<Bilingual> {
    layerglass_core::keybinding_action(&action).cloned()
}

/// Looks up a field's description for this kind of item.
#[uniffi::export]
pub fn field_sentence(tool: ToolId, owner: FieldOwner, field: String) -> Option<Bilingual> {
    layerglass_core::field_sentence(tool, owner, &field).cloned()
}

/// Lists hook events for `tool` and when they fire, in the order given in the official
/// documentation.
#[uniffi::export]
pub fn hook_events(tool: ToolId) -> Vec<HookEvent> {
    layerglass_core::hook_events(tool)
}

/// Returns the page the documentation button opens in the detail pane. Settings and configuration
/// keys link to their entries when available. Shortcuts and custom themes have dedicated links.
/// Other items fall back to the kind or tool page. Returns `None` if no page is available.
#[uniffi::export]
pub fn item_docs(tool: ToolId, item: Item, kind: KindId) -> Option<Bilingual> {
    layerglass_core::item_docs(tool, &item, kind)
}
