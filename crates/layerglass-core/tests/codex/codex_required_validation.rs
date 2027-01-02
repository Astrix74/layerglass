//! If the structure or directory of the managed requirements is invalid, hook and MCP states remain
//! unknown. Valid lower layers stay visible.

use crate::fixtures::Fixture;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use layerglass_core::model::{
    ConfigurationDiagnostic, DefinitionShape, Detail, DiagnosticReason, HookOff, KindId, McpOff,
    Setup, ToolId,
};
use layerglass_core::{
    PreferenceKey, PreferenceValue, Preferences, Scan, scan, scan_with_preferences,
};
use std::sync::Arc;

fn setup(scanned: &Scan) -> &Setup {
    &scanned
        .report()
        .tools
        .iter()
        .find(|tool| tool.id == ToolId::Codex)
        .expect("Codex")
        .setups[0]
}

fn fixture() -> Fixture {
    let f = Fixture::new();
    f.home(
        ".codex/config.toml",
        &format!(
            "[mcp_servers.docs]\ncommand=\"server\"\n[projects.\"{}\"]\ntrust_level=\"trusted\"\n",
            f.path("work/app").display()
        ),
    );
    f.home("work/app/.codex/config.toml", "[features]\nhooks=true\n");
    f.home(
        ".codex/hooks.json",
        r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"check"}]}]}}"#,
    );
    f
}

fn assert_unknown(scanned: &Scan) {
    let current = setup(scanned);
    for kinds in [
        current.kinds.clone(),
        layerglass_core::rules::effective_kinds(current, &current.projects[0]),
    ] {
        let mcp = kinds
            .iter()
            .find(|kind| kind.id == KindId::CodexMcp)
            .expect("MCP");
        let Detail::McpServer(server) = &mcp.items[0].detail else {
            panic!("server")
        };
        assert_eq!(server.off, Some(McpOff::UnknownRequirements));
        let hooks = kinds
            .iter()
            .find(|kind| kind.id == KindId::CodexHooks)
            .expect("hooks");
        assert!(hooks.items.iter().all(|item| matches!(&item.detail, Detail::Hook(hook) if hook.off == Some(HookOff::UnknownRequirements))));
    }
}

#[test]
fn invalid_consumed_requirement_types_never_become_default_enabled_states() {
    for requirement in [
        "[features]\nhooks=\"disabled\"\n",
        "[feature_requirements]\nmemories=1\n",
        "allow_managed_hooks_only=\"true\"\n",
        "model_provider=2\n",
        "model_providers=[]\n",
        "model_catalog_json=\"relative.json\"\n",
        "[mcp_servers.docs.identity]\ncommand=23\n",
        "[mcp_servers.docs.identity.url]\nmatch=\"regex\"\nexpression=\"[\"\n",
        "[plugins.\"plugin@local\"]\nmcp_servers=false\n",
        "[hooks]\nStop=23\n",
        "[features]\nhooks=true\n[feature_requirements]\nhooks=false\n",
        "[[hooks.Stop]]\n[[hooks.Stop.hooks]]\ntype=\"command\"\n",
    ] {
        let f = fixture();
        f.system("etc/codex/requirements.toml", requirement);
        let scanned = scan(&f.roots);
        assert_unknown(&scanned);
        assert!(setup(&scanned).provider.is_none());
    }
}

struct RequiredPreference {
    text: String,
    forced: bool,
}

impl Preferences for RequiredPreference {
    fn read(&self, key: PreferenceKey) -> Option<PreferenceValue> {
        (key == PreferenceKey::CodexRequirements).then(|| PreferenceValue {
            value: Some(STANDARD.encode(&self.text)),
            forced: self.forced,
        })
    }
}

fn managed_hooks(directory: &str, command: &str) -> String {
    format!(
        "[hooks]\nmanaged_dir=\"{directory}\"\n[[hooks.Stop]]\n[[hooks.Stop.hooks]]\ntype=\"command\"\ncommand=\"{command}\"\n"
    )
}

#[test]
fn conflicting_managed_hook_directories_make_both_tool_and_project_states_unknown() {
    let f = fixture();
    let first = f
        .home("hooks/first/check.sh", "true")
        .parent()
        .expect("dir")
        .to_owned();
    let second = f
        .home("hooks/second/check.sh", "true")
        .parent()
        .expect("dir")
        .to_owned();
    f.system(
        "etc/codex/requirements.toml",
        &managed_hooks(&first.to_string_lossy(), "first"),
    );
    let scanned = scan_with_preferences(
        &f.roots,
        Arc::new(RequiredPreference {
            text: managed_hooks(&second.to_string_lossy(), "second"),
            forced: true,
        }),
    );
    assert_unknown(&scanned);
}

#[test]
fn matching_managed_directories_append_hooks_and_ignore_the_other_platform_directory() {
    let f = fixture();
    let directory = f
        .home("hooks/shared/check.sh", "true")
        .parent()
        .expect("dir")
        .to_owned();
    let first = managed_hooks(&directory.to_string_lossy(), "first").replace(
        "[[hooks.Stop]]",
        "windows_managed_dir='C:\\first'\n[[hooks.Stop]]",
    );
    let second = managed_hooks(&directory.to_string_lossy(), "second").replace(
        "[[hooks.Stop]]",
        "windows_managed_dir='C:\\second'\n[[hooks.Stop]]",
    );
    f.system("etc/codex/requirements.toml", &first);
    let scanned = scan_with_preferences(
        &f.roots,
        Arc::new(RequiredPreference {
            text: second,
            forced: true,
        }),
    );
    let hooks = setup(&scanned)
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::CodexHooks)
        .expect("hooks");
    assert_eq!(hooks.items.len(), 3);
    assert!(
        hooks
            .items
            .iter()
            .all(|item| matches!(&item.detail, Detail::Hook(hook) if hook.off.is_none()))
    );
    assert!(
        hook_issues(&scanned).is_empty(),
        "{:?}",
        hook_issues(&scanned)
    );
}

#[test]
fn an_invalid_unforced_preference_keeps_the_valid_system_requirements_effective() {
    let f = fixture();
    f.system("etc/codex/requirements.toml", "[features]\nhooks=false\n");
    let scanned = scan_with_preferences(
        &f.roots,
        Arc::new(RequiredPreference {
            text: "[features]\nhooks=\"invalid\"\n".to_owned(),
            forced: false,
        }),
    );
    let hooks = setup(&scanned)
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::CodexHooks)
        .expect("hooks");
    assert!(hooks.items.iter().all(
        |item| matches!(&item.detail, Detail::Hook(hook) if hook.off == Some(HookOff::FeatureOff))
    ));
}

#[test]
fn empty_hook_groups_and_exact_mcp_identities_keep_their_documented_defaults() {
    let f = fixture();
    f.home(
        ".codex/config.toml",
        "[mcp_servers.docs]\nurl=\"https://example.com/mcp\"\n",
    );
    f.system("etc/codex/requirements.toml", "[mcp_servers.docs.identity]\nurl=\"https://example.com/mcp\"\ncommand=23\n[[hooks.Stop]]\nmatcher=\"anything\"\n");
    let scanned = scan(&f.roots);
    for kind in &setup(&scanned).kinds {
        for item in &kind.items {
            match &item.detail {
                Detail::McpServer(server) => assert!(server.off.is_none()),
                Detail::Hook(hook) => assert!(hook.off.is_none()),
                _ => {}
            }
        }
    }
    assert!(
        hook_issues(&scanned).is_empty(),
        "{:?}",
        hook_issues(&scanned)
    );
}

#[test]
fn managed_hook_directories_must_exist_and_integer_options_accept_toml_syntax() {
    let f = fixture();
    let missing = f.path("hooks/missing");
    let required = managed_hooks(&missing.to_string_lossy(), "check").replace(
        "command=\"check\"",
        "command=\"check\"\ntimeout=0x10\nadditionalContextLimit=1_000",
    );
    f.system("etc/codex/requirements.toml", &required);
    assert_unknown(&scan(&f.roots));
    f.home("hooks/missing/check.sh", "true");
    let scanned = scan(&f.roots);
    let hooks = setup(&scanned)
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::CodexHooks)
        .expect("hooks");
    assert!(
        hooks
            .items
            .iter()
            .all(|item| matches!(&item.detail, Detail::Hook(hook) if hook.off.is_none()))
    );
}

fn hook_issues(scan: &Scan) -> Vec<ConfigurationDiagnostic> {
    layerglass_core::rules::setup_diagnostics(scan.report(), &[])
        .into_iter()
        .find(|setup| setup.tool == ToolId::Codex)
        .unwrap()
        .diagnostics
        .into_iter()
        .filter(|issue| issue.kind == KindId::CodexHooks)
        .collect()
}

#[test]
fn hook_handler_lists_can_be_omitted_but_cannot_be_scalars() {
    let f = fixture();
    f.system("etc/codex/requirements.toml", "[[hooks.Stop]]\nhooks = 1\n");
    let scanned = scan(&f.roots);
    let issues = hook_issues(&scanned);
    assert!(
        issues.iter().any(|issue| matches!(
            issue.reason,
            DiagnosticReason::Structure {
                expected: DefinitionShape::List
            }
        ) && scanned
            .report()
            .files
            .iter()
            .any(|file| file.id == issue.source.file && file.path.ends_with("requirements.toml"))),
        "{issues:?}"
    );

    f.system(
        "etc/codex/requirements.toml",
        "[hooks]\nFutureEvent = 'ignored'\n",
    );
    f.system(
        "etc/codex/hooks.json",
        r#"{"hooks":{"Stop":[{"matcher":"any"}],"windows_managed_dir":"bad"}}"#,
    );
    let scanned = scan(&f.roots);
    let issues = hook_issues(&scanned);
    assert!(issues.is_empty(), "{issues:?}");
}
