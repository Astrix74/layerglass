//! The interface and search look up descriptions by the settings files and item types registered
//! for each tool.
use crate::catalog::settings::SettingsTable;
use crate::model::{Bilingual, ConfigDomain, FieldOwner, HookEvent, ToolId, Topic};

impl ToolId {
    /// Finds the catalog the tool registered for this kind of settings file.
    pub(super) fn settings_table(self, domain: ConfigDomain) -> Option<&'static SettingsTable> {
        self.descriptor()?
            .texts?
            .settings
            .iter()
            .find(|(d, _)| *d == domain)
            .map(|(_, table)| std::sync::LazyLock::force(table))
    }
}

/// Lists all settings groups for this tool in file registration order.
pub fn setting_topics(tool: ToolId) -> Vec<Topic> {
    let Some(texts) = tool.descriptor().and_then(|info| info.texts) else {
        return Vec::new();
    };
    texts
        .settings
        .iter()
        .flat_map(|(_, table)| table.topics())
        .cloned()
        .collect()
}

/// Looks up a one-sentence description of a settings key using its documented spelling.
pub fn setting_sentence(
    tool: ToolId,
    domain: ConfigDomain,
    written: &str,
) -> Option<&'static Bilingual> {
    Some(&tool.settings_table(domain)?.get(written)?.sentence)
}

/// Items of the same kind can have their own field descriptions.
pub fn field_sentence(tool: ToolId, owner: FieldOwner, field: &str) -> Option<&'static Bilingual> {
    tool.descriptor()?
        .texts?
        .fields?
        .rows
        .get(&owner)?
        .iter()
        .find(|row| row.field == field)
        .map(|row| &row.sentence)
}

/// Lists events and when they fire in the order used by the official documentation.
pub fn hook_events(tool: ToolId) -> Vec<HookEvent> {
    tool.descriptor()
        .and_then(|info| info.texts?.fields)
        .map(|fields| fields.events.clone())
        .unwrap_or_default()
}

#[cfg(test)]
#[path = "../../tests/unit/tools/texts.rs"]
mod tests;
