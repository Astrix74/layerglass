//! Masks component names after rule evaluation so the window and search use the same names.

use std::collections::HashMap;

/// Masks component names in place after merging. The snapshot keeps no separate copy from which the
/// original names could be recovered.
pub(super) fn protect_component_labels(
    tools: &mut [crate::model::Tool],
    mcp_labels: &HashMap<String, String>,
) {
    use crate::model::Detail;
    let protect = |item: &mut crate::model::Item| {
        match &mut item.detail {
            Detail::Plugin(plugin) => {
                plugin.plugin_id = crate::redact::mask(&plugin.plugin_id);
                plugin.marketplace = crate::redact::mask(&plugin.marketplace);
                if let Some(version) = &mut plugin.version {
                    *version = crate::redact::mask(version);
                }
            }
            // The reader registers display names from the file structure. Approval and override
            // checks use native keys. Switch back to display names before generating the report.
            Detail::McpServer(_) => {
                if let Some(label) = mcp_labels.get(&item.id) {
                    item.name.clone_from(label);
                }
                return;
            }
            Detail::Skill(skill) => skill.command = crate::redact::mask(&skill.command),
            Detail::Workflow(workflow) => workflow.command = crate::redact::mask(&workflow.command),
            _ if item.plugin.is_none() => return,
            _ => {}
        }
        item.name = crate::redact::mask(&item.name);
    };
    for setup in tools.iter_mut().flat_map(|tool| &mut tool.setups) {
        for item in setup.kinds.iter_mut().flat_map(|kind| &mut kind.items) {
            protect(item);
        }
        for project in &mut setup.projects {
            for item in project
                .kinds
                .iter_mut()
                .flat_map(|kind| &mut kind.items)
                .chain(&mut project.restated)
            {
                protect(item);
            }
        }
    }
}
