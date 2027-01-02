//! Selects documentation links for kind pages and item details from each tool's own catalog.
use crate::catalog::keybindings;
use crate::model::{Bilingual, ConfigDomain, Detail, Item, KindId, KindInfo, ToolId};

/// The page describing which files a tool reads and where they live. Returns `None` if the tool
/// isn't registered.
pub fn all_files_docs(tool: ToolId) -> Option<Bilingual> {
    Some(tool.descriptor()?.docs.into())
}

/// Looks up the name, description and link by tool because the same kind ID can have different
/// names.
pub fn kind_info(tool: ToolId, kind: KindId) -> Option<&'static KindInfo> {
    tool.kind_infos().iter().find(|info| info.kind == kind)
}

/// Returns the documentation link for this kind, falling back to the tool's main documentation.
pub fn kind_docs(tool: ToolId, kind: KindId) -> Option<Bilingual> {
    kind_info(tool, kind)
        .map(|info| info.docs.clone())
        .or_else(|| all_files_docs(tool))
}

/// The page opened by the documentation button in the detail column. A documented setting key opens
/// its entry in the settings reference. Keyboard shortcuts open the shortcuts page, custom themes
/// open the section on custom themes and other items open the documentation for their kind. `kind`
/// is the item's kind. Returns `None` if no page is available.
pub fn item_docs(tool: ToolId, item: &Item, kind: KindId) -> Option<Bilingual> {
    let kind_page = || kind_docs(tool, kind);
    match &item.detail {
        // Only keys listed under a documented group have their own entries. A literal key named
        // `permissions.allow` isn't the documented key, so `claude/settings/keys.rs` leaves it
        // ungrouped. Open the settings page itself.
        Detail::Setting(setting) if setting.topic.is_some() => tool
            .settings_table(ConfigDomain::Config)
            .and_then(|t| t.link(&setting.key))
            .or_else(kind_page),
        Detail::ConfigKey(key) => {
            if let Some(link) = key
                .doc_key
                .as_deref()
                .and_then(|written| tool.settings_table(key.domain)?.link(written))
            {
                return Some(link);
            }
            if key.domain != ConfigDomain::Requirements {
                return kind_page();
            }

            kind_page().map(|mut docs| {
                docs.en.push_str("#requirementstoml");
                docs.zh.push_str("#requirementstoml");
                docs
            })
        }
        Detail::Keybinding(_) => keybindings::docs(),
        Detail::Theme(_) => tool.descriptor()?.texts?.kinds.themes.clone(),
        _ => kind_page(),
    }
}

/// Checks a URL against the tool registry before the interface opens it. A configuration file can't
/// add a URL to the registry.
pub fn is_registered_docs(url: &str) -> bool {
    ToolId::supported()
        .filter_map(ToolId::descriptor)
        .any(|info| {
            info.docs.en == url
                || info.docs.zh == url
                || info
                    .texts
                    .is_some_and(|texts| texts.kinds.contains_link(url))
        })
}
