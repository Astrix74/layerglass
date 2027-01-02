//! Settings that cause Codex to reject the entire configuration are reported on the line where they
//! appear. The issue no longer applies to a project that overrides the value.

#[path = "codex_startup/selected.rs"]
mod selected;
#[path = "codex_startup/servers_and_hooks.rs"]
mod servers_and_hooks;
#[path = "codex_startup/values.rs"]
mod values;

use crate::fixtures::Fixture;
use layerglass_core::model::{ConfigurationDiagnostic, DiagnosticReason, KindId, Tool, ToolId};
use layerglass_core::{Scan, rules, scan};

/// The reason for an issue, its line, and the name of the settings row that flags it.
type Found = (DiagnosticReason, u32, String);

/// Codex in the report.
fn codex(scan: &Scan) -> &Tool {
    scan.report()
        .tools
        .iter()
        .find(|tool| tool.id == ToolId::Codex)
        .unwrap()
}

/// Converts diagnostics to a form that's easy to compare.
fn found(scan: &Scan, issues: Vec<ConfigurationDiagnostic>) -> Vec<Found> {
    let setup = &codex(scan).setups[0];
    issues
        .into_iter()
        .map(|issue| {
            assert!(matches!(issue.kind, KindId::CodexConfig | KindId::CodexMcp));
            let ignored = matches!(issue.reason, DiagnosticReason::SettingLocation { .. });
            assert_eq!(issue.blocks_configuration, !ignored);
            let item = setup
                .kinds
                .iter()
                .chain(setup.projects.iter().flat_map(|project| &project.kinds))
                .flat_map(|kind| &kind.items)
                .find(|item| Some(&item.id) == issue.source.item.as_ref())
                .unwrap();
            (
                issue.reason,
                issue.source.lines.unwrap().from,
                item.name.clone(),
            )
        })
        .collect()
}

/// Issues on the tool page.
fn on_the_tool_page(scan: &Scan) -> Vec<Found> {
    let issues = rules::setup_diagnostics(scan.report(), &[])
        .into_iter()
        .find(|configuration| configuration.tool == ToolId::Codex)
        .unwrap()
        .diagnostics;
    found(scan, issues)
}

/// Issues in the first project.
fn in_the_project(scan: &Scan) -> Vec<Found> {
    let setup = &codex(scan).setups[0];
    let project = rules::project_configuration(scan.report(), setup, &setup.projects[0]);
    found(scan, project.diagnostics)
}

#[test]
fn settings_codex_no_longer_accepts_are_reported_on_their_own_line() {
    let f = Fixture::new();
    f.home(
        ".codex/config.toml",
        "model = 'gpt'\nprofile = 'work'\napproval_policy = 'untrusted'\n[model_providers.local]\nname = 'Local'\nbase_url = 'http://localhost:1'\nwire_api = 'chat'\n",
    );
    let retired = |line, name: &str| (DiagnosticReason::PreventsStartup, line, name.to_owned());
    assert_eq!(
        on_the_tool_page(&scan(&f.roots)),
        [
            retired(2, "profile"),
            retired(3, "approval_policy"),
            retired(7, "model_providers"),
        ]
    );
}

#[test]
fn a_project_that_replaces_the_value_can_still_start() {
    let f = Fixture::new();
    f.home(
        ".codex/config.toml",
        &format!(
            "approval_policy = 'untrusted'\n[projects.\"{}\"]\ntrust_level = 'trusted'\n",
            f.path("project").display()
        ),
    );
    f.home("project/AGENTS.md", "Instructions");
    let inherited = scan(&f.roots);
    assert_eq!(on_the_tool_page(&inherited).len(), 1);
    assert_eq!(in_the_project(&inherited).len(), 1);

    f.home(
        "project/.codex/config.toml",
        "approval_policy = 'on-request'\n",
    );
    let replaced = scan(&f.roots);
    assert_eq!(on_the_tool_page(&replaced).len(), 1);
    assert!(in_the_project(&replaced).is_empty());
}

#[test]
fn a_provider_must_be_built_in_or_defined() {
    let f = Fixture::new();
    let missing = (
        DiagnosticReason::UnavailableProvider,
        1,
        "model_provider".to_owned(),
    );
    for (config, expected) in [
        ("model_provider = 'proxy'\n", vec![missing.clone()]),
        ("model_provider = 'ollama-chat'\n", vec![missing.clone()]),
        ("model_provider = 'ollama'\n", vec![]),
        (
            "model_provider = 'proxy'\n[model_providers.proxy]\nname = 'Proxy'\nbase_url = 'https://proxy.invalid'\n",
            vec![],
        ),
    ] {
        f.home(".codex/config.toml", config);
        assert_eq!(on_the_tool_page(&scan(&f.roots)), expected, "{config}");
    }
}

#[test]
fn a_provider_outside_the_managed_list_is_not_available() {
    let f = Fixture::new();
    f.home(".codex/config.toml", "model_provider = 'ollama'\n");
    f.system(
        "etc/codex/requirements.toml",
        "allowed_model_providers = ['openai']\n",
    );
    assert_eq!(
        on_the_tool_page(&scan(&f.roots)),
        [(
            DiagnosticReason::UnavailableProvider,
            1,
            "model_provider".to_owned()
        )]
    );
    // The configuration server supplies more providers, so the local list is incomplete.
    f.system(
        "etc/codex/requirements.toml",
        "[config_server]\nurl = 'https://config.invalid'\n",
    );
    f.home(".codex/config.toml", "model_provider = 'from-server'\n");
    assert!(on_the_tool_page(&scan(&f.roots)).is_empty());
}

#[test]
fn the_managed_fallback_does_not_hide_a_retired_approval_policy() {
    let f = Fixture::new();
    f.home(".codex/config.toml", "approval_policy = 'untrusted'\n");
    f.system(
        "etc/codex/requirements.toml",
        "allowed_approval_policies = ['on-request']\n",
    );
    assert_eq!(on_the_tool_page(&scan(&f.roots)).len(), 1);

    // When `untrusted` is first in the list, it serves only as a fallback.
    f.home(".codex/config.toml", "approval_policy = 'never'\n");
    f.system(
        "etc/codex/requirements.toml",
        "allowed_approval_policies = ['untrusted', 'on-request']\n",
    );
    assert!(on_the_tool_page(&scan(&f.roots)).is_empty());
}
