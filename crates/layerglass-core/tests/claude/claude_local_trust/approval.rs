// Propagate uncertainty about local approval by name while preserving confirmed managed approvals
// and denials.

use super::*;

#[test]
fn unknown_named_approvals_only_affect_the_named_servers() {
    let fx = fixture(r#"{"enabledMcpjsonServers":["server"]}"#, false, true);
    fx.home(
        "repo/parent/child/.mcp.json",
        r#"{"mcpServers":{"server":{"command":"x"},"other":{"command":"y"}}}"#,
    );
    let scan = scan(&fx.roots);
    let here = project(scan.report());
    assert_eq!(server(here).off, Some(McpOff::UnknownLocalTrust));
    assert!(here.kinds.iter().flat_map(|kind| &kind.items).any(|item| item.name == "other" && matches!(&item.detail, Detail::McpServer(server) if server.off == Some(McpOff::NotApproved))));
}

#[test]
fn effective_admin_approval_and_explicit_rejection_stay_certain() {
    let fx = fixture(r#"{"enableAllProjectMcpServers":false}"#, false, true);
    fx.system(
        "Library/Application Support/ClaudeCode/managed-settings.json",
        r#"{"enableAllProjectMcpServers":true}"#,
    );
    assert_eq!(server(project(scan(&fx.roots).report())).off, None);
    fx.home(
        ".claude/settings.json",
        r#"{"disabledMcpjsonServers":["server"]}"#,
    );
    assert_eq!(
        server(project(scan(&fx.roots).report())).off,
        Some(McpOff::Rejected)
    );
}
