//! For Codex MCP servers, check for unreadable configuration first, then the plugin override, the
//! server switch, and managed requirements. As documented in the official config reference,
//! `plugins.<id>.mcp_servers.<name>.enabled` overrides the plugin's own `enabled` value when set.
//! It can disable a server or enable one the plugin disables by default (see
//! `apply_plugin_mcp_server_enablement` in `core-plugins/src/loader.rs` in Codex 0.180.0).

use super::requirements;
use crate::model::{McpOff, Use, UseHow, UseState};
use crate::tools::codex::config::{Effective, Value};

/// Records the plugin switch in `uses` so the detail view can open its source. Reports unknown
/// requirements only if the configuration is readable and no switch disables the server. Readable
/// lower-priority requirements remain available for display.
pub(super) fn read(
    effective: &Effective,
    plugin: Option<&str>,
    server: &Value,
    uses: &mut Vec<Use>,
) -> Option<McpOff> {
    let plugin_off = plugin.and_then(|plugin| {
        let root = effective.resolved()?;
        // Disable the server whenever the legacy authentication policy field is present so the
        // policy can't silently stop working. See `apply_plugin_mcp_server_enablement` in
        // core-plugins/src/loader.rs.
        if root
            .at(&["plugins", plugin, "mcp_servers", server.name(), "ema_auth"])
            .is_some()
        {
            return Some(true);
        }
        let names = ["plugins", plugin, "mcp_servers", server.name(), "enabled"];
        let mut value = root;
        let mut shown = Vec::new();
        for name in names {
            value = value.get(name)?;
            shown.push(value.shown_name());
        }
        let enabled = value.boolean()?;
        uses.push(Use {
            problem: None,
            written: None,
            how: UseHow::Switch,
            text: format!("{} = {enabled}", shown.join(".")),
            state: UseState::Found,
            item: None,
            file: Some(value.original.file.to_owned()),
        });
        Some(!enabled)
    });
    if effective.files.config_unreadable_for("mcp_servers")
        || effective.files.config_unreadable_for("plugins")
    {
        Some(McpOff::UnknownConfig)
    } else if plugin_off == Some(true) {
        Some(McpOff::PluginDisabled)
    } else if plugin_off.is_none() && server.get("enabled").and_then(Value::boolean) == Some(false)
    {
        Some(McpOff::Disabled)
    } else if effective.files.requirements_unknown() {
        Some(McpOff::UnknownRequirements)
    } else if !requirements::allows(effective, plugin, server) {
        Some(McpOff::Requirement)
    } else {
        None
    }
}
