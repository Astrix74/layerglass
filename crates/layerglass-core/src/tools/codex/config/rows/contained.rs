//! Links configuration tables to items. A row lists the items declared in its table. The default
//! plugin switch also links to the plugins it actually controls. Inline hooks in managed
//! requirements retain their links, while plugin and MCP allow lists act as constraints.

use crate::format::json::{Json, Member};
use crate::model::{ConfigDomain, Detail, Kind, KindId, Use, UseHow, UseState};

/// Returns links to the items in the row for `table`. `others` holds the kinds already read. `file`
/// and `row` identify the current file and configuration row. Matches MCP servers and hooks by
/// declaring file and plugins by original member and the actual source of the switch.
pub(super) fn uses(
    table: &Member,
    domain: ConfigDomain,
    others: &[&Kind],
    file: &str,
    row: &str,
) -> Vec<Use> {
    let kind_id = match (domain, table.name.as_str()) {
        (ConfigDomain::Config, "mcp_servers") => KindId::CodexMcp,
        (_, "hooks") => KindId::CodexHooks,
        (ConfigDomain::Config, "plugins") => KindId::CodexPlugins,
        _ => return Vec::new(),
    };
    let has_default = table
        .value
        .get("_default")
        .and_then(|default| default.get("enabled"))
        .is_some_and(|enabled| matches!(enabled.value, Json::Bool(_)));
    others
        .iter()
        .filter(|kind| kind.id == kind_id)
        .flat_map(|kind| &kind.items)
        .filter(|item| match &item.detail {
            Detail::Plugin(plugin) => {
                // Explicitly declared plugins always belong to this table. Keep the link even if a
                // higher layer or the master switch overrides the declaration.
                table.value.get(&plugin.plugin_id).is_some()
                    || (has_default
                        && plugin
                            .switches
                            .iter()
                            .any(|switch| switch.item.as_deref() == Some(row)))
            }
            _ => item.file == file,
        })
        .map(|item| Use {
            problem: None,
            written: None,
            how: UseHow::Has,
            text: item.name.clone(),
            state: UseState::Found,
            item: Some(item.id.clone()),
            file: None,
        })
        .collect()
}
