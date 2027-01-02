//! Project MCP approvals. Combined settings identify confirmed and uncertain approval sources. The
//! project record adds the user's saved choices. Plugins in project directories use the full
//! `plugin:<plugin>:<server>` name. See <https://code.claude.com/docs/en/mcp>.

use crate::format::json::{Json, Node};
use crate::model::McpOff;
use crate::reading::Builder;
use crate::tools::claude::settings::{Effective, Files};

/// Checks approval for servers in the project's `.mcp.json`. Considers
/// `enableAllProjectMcpServers`, `enabledMcpjsonServers`, and `disabledMcpjsonServers` in any
/// settings file and the project's global configuration record after the user answers a prompt (see
/// settings-reference). The record was observed on this Mac on 2026-11-04. Until the project is
/// trusted, its own settings files can deny servers but can't approve any (see "Project server
/// approvals and workspace trust" in mcp).
pub(super) struct Approval {
    /// The value of `enableAllProjectMcpServers` from the highest-priority file that sets it.
    all: Option<bool>,
    enabled: Vec<String>,
    disabled: Vec<String>,
    /// An unconfirmed local value takes precedence over the approval setting in use and could
    /// change the result.
    unknown_all: bool,
    /// Servers named in `enabledMcpjsonServers` in files whose trust status is unknown.
    unknown_enabled: Vec<String>,
}

impl Approval {
    /// Reads approvals from the combined settings and global configuration record. The settings in
    /// `effective` already exclude authorization keys that fail trust checks. The global file comes
    /// from `files`, and `recorded_as` points to the project record in it.
    pub(super) fn read(
        files: &Files,
        effective: &Effective,
        recorded_as: &str,
        b: &Builder,
    ) -> Self {
        let mut approval = Self {
            all: effective.boolean("enableAllProjectMcpServers"),
            enabled: effective
                .strings("enabledMcpjsonServers")
                .into_iter()
                .map(str::to_owned)
                .collect(),
            disabled: effective
                .strings("disabledMcpjsonServers")
                .into_iter()
                .map(str::to_owned)
                .collect(),
            unknown_all: false,
            unknown_enabled: Vec::new(),
        };
        let record = files
            .global
            .as_ref()
            .and_then(|id| b.loaded(id)?.node()?.get("projects")?.get(recorded_as));
        if let Some(record) = record {
            approval
                .disabled
                .extend(names(record, "disabledMcpjsonServers"));
            approval.approve(record);
        }
        let winner = effective
            .get(&["enableAllProjectMcpServers"])
            .map(|value| value.document.file);
        let mut before_winner = true;
        for document in &effective.documents {
            if Some(document.file) == winner {
                before_winner = false;
            }
            if matches!(document.trust, crate::model::SettingTrust::Unknown { .. }) {
                if before_winner
                    && document
                        .node
                        .get("enableAllProjectMcpServers")
                        .and_then(|node| match node.value {
                            Json::Bool(value) => Some(value),
                            _ => None,
                        })
                        .is_some_and(|value| value != approval.all.unwrap_or(false))
                {
                    approval.unknown_all = true;
                }
                approval
                    .unknown_enabled
                    .extend(names(document.node, "enabledMcpjsonServers"));
            }
        }
        approval
    }

    /// Adds approvals from the saved project record. `get_or_insert` keeps any higher-priority
    /// value of `enableAllProjectMcpServers` from settings.
    fn approve(&mut self, node: &Node) {
        if let Some(Json::Bool(all)) = node.get("enableAllProjectMcpServers").map(|n| &n.value) {
            self.all.get_or_insert(*all);
        }
        self.enabled.extend(names(node, "enabledMcpjsonServers"));
    }

    /// Denial takes precedence over approval. Returns `None` for approval or a reason for denial,
    /// pending approval, or unresolved local trust.
    pub(super) fn off(&self, server: &str) -> Option<McpOff> {
        let named = |list: &[String]| list.iter().any(|name| name == server);
        if named(&self.disabled) {
            Some(McpOff::Rejected)
        } else if named(&self.enabled) {
            None
        } else if self.unknown_all {
            Some(McpOff::UnknownLocalTrust)
        } else if self.all == Some(true) {
            None
        } else if named(&self.unknown_enabled) {
            Some(McpOff::UnknownLocalTrust)
        } else {
            Some(McpOff::NotApproved)
        }
    }
}

/// Returns the strings listed under `key` in file `node`. Returns an empty list for other value
/// types and skips nonstring list items.
pub(super) fn names(node: &Node, key: &str) -> Vec<String> {
    match node.get(key).map(|n| &n.value) {
        Some(Json::Array(list)) => list
            .iter()
            .filter_map(|n| n.as_str().map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    }
}
