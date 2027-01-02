//! Codex project settings reuse the scan's merge results. Tests layer order, whole-array
//! replacement, and configuration row sources.

use crate::fixtures::Fixture;
use layerglass_core::model::{DiagnosticReason, DiagnosticState, KindId, MergeHow, Source, ToolId};
use layerglass_core::{rules, scan};

#[test]
fn project_values_replace_arrays_and_preserve_each_contributing_configuration_row() {
    let f = Fixture::new();
    f.home(".codex/config.toml", &format!("model=\"user\"\n[projects.\"{}\"]\ntrust_level=\"trusted\"\n[mcp_servers.docs.env]\nB=\"user\"\n", f.path("work/app").display()));
    f.system("etc/codex/config.toml", "model=\"system\"\n[mcp_servers.docs]\ncommand=\"node\"\nargs=[\"system\",\"old\"]\n[mcp_servers.docs.env]\nA=\"system\"\nB=\"system\"\n");
    f.home("work/app/.codex/config.toml", "model=\"project\"\n[mcp_servers.docs]\nargs=[\"project\"]\n[mcp_servers.docs.env]\nC=\"project\"\n");
    let scan = scan(&f.roots);
    let setup = &scan
        .report()
        .tools
        .iter()
        .find(|tool| tool.id == ToolId::Codex)
        .expect("Codex")
        .setups[0];
    let project = &setup.projects[0];
    let settings = project.settings.as_ref().expect("settings");
    let kinds = rules::effective_kinds(setup, project);
    let rows = &kinds
        .iter()
        .find(|kind| kind.id == KindId::CodexConfig)
        .expect("config")
        .items;
    let model = settings
        .merged
        .iter()
        .find(|key| key.key == "model")
        .expect("model");
    assert_eq!(model.value.as_ref().unwrap().text, "project");
    assert_eq!(model.how, MergeHow::Wins);
    assert_eq!(model.winner, model.all[0]);
    assert_eq!(
        model
            .all
            .iter()
            .map(|id| rows.iter().find(|row| row.id == *id).expect("row").source)
            .collect::<Vec<_>>(),
        [Source::Project, Source::User, Source::Managed]
    );
    let mcp = settings
        .merged
        .iter()
        .find(|key| key.key == "mcp_servers")
        .expect("MCP");
    assert_eq!(mcp.how, MergeHow::Combined);
    assert_eq!(mcp.all.len(), 3);
    let entries = &mcp.value.as_ref().unwrap().entries;
    let args = entries
        .iter()
        .position(|entry| entry.name.as_deref() == Some("args"))
        .expect("args");
    assert_eq!(entries[args].count, 1);
    assert_eq!(entries[args + 1].text, "project");
    assert_eq!(entries[args + 1].depth, entries[args].depth + 1);
    assert_eq!(
        entries
            .iter()
            .find(|entry| entry.name.as_deref() == Some("env"))
            .expect("env")
            .count,
        3
    );
    for (name, expected, path) in [
        ("A", "system", "etc/codex/config.toml"),
        ("B", "user", ".codex/config.toml"),
        ("C", "project", "work/app/.codex/config.toml"),
    ] {
        let value = entries
            .iter()
            .find(|entry| entry.name.as_deref() == Some(name))
            .expect("value");
        let written = value.written.as_ref().expect("source");
        let file = scan
            .report()
            .files
            .iter()
            .find(|file| file.id == written.file)
            .expect("file");
        assert!(file.path.ends_with(path));
        if let Some(secret) = value.secret {
            assert_eq!(
                scan.reveal_secret(&file.id, secret, &file.revision)
                    .expect("secret"),
                expected
            );
        } else {
            assert_eq!(value.text, expected);
        }
    }
}

#[test]
#[allow(clippy::disallowed_methods)] // Changes the source type within the same temporary fixture.
fn trusted_broken_configuration_keeps_candidates_without_claiming_an_effective_value() {
    let f = Fixture::new();
    f.home("work/app/.git/HEAD", "ref: refs/heads/fixture\n");
    let trust = |level| {
        format!(
            "model=\"user\"\n[projects.\"{}\"]\ntrust_level=\"{level}\"\n",
            f.path("work/app").display()
        )
    };
    f.home(".codex/config.toml", &trust("trusted"));
    let project_config = "work/app/.codex/config.toml";
    f.home(project_config, "model = [\n");
    let broken = scan(&f.roots);
    let settings = |s: &layerglass_core::Scan| {
        s.report()
            .tools
            .iter()
            .find(|tool| tool.id == ToolId::Codex)
            .unwrap()
            .setups[0]
            .projects[0]
            .settings
            .as_ref()
            .unwrap()
            .clone()
    };
    let view = |scan: &layerglass_core::Scan| {
        let report = scan.report();
        let setup = &report
            .tools
            .iter()
            .find(|tool| tool.id == ToolId::Codex)
            .unwrap()
            .setups[0];
        rules::project_configuration(report, setup, &setup.projects[0])
    };
    let candidate = settings(&broken);
    assert_eq!(candidate.count, 0);
    assert_eq!(
        candidate
            .merged
            .iter()
            .find(|key| key.key == "model")
            .unwrap()
            .value
            .as_ref()
            .unwrap()
            .text,
        "user"
    );
    let failed = broken
        .report()
        .files
        .iter()
        .find(|file| file.id == candidate.unresolved[0])
        .unwrap();
    assert!(failed.path.ends_with(project_config) && failed.error.is_some());
    let current = view(&broken);
    let diagnostics: Vec<_> = current
        .diagnostics
        .iter()
        .filter(|issue| issue.source.file == failed.id)
        .collect();
    assert_eq!(diagnostics.len(), 1, "{:?}", current.diagnostics);
    let issue = diagnostics[0];
    assert_eq!(issue.kind, KindId::CodexConfig);
    assert_eq!(issue.state, DiagnosticState::Problem);
    assert!(
        matches!(issue.reason, DiagnosticReason::Syntax { error } if Some(error) == failed.error)
    );
    assert_eq!(issue.source.lines.unwrap().from, 1);

    f.home(".codex/config.toml", &trust("untrusted"));
    let untrusted = scan(&f.roots);
    assert!(settings(&untrusted).unresolved.is_empty());
    assert!(
        view(&untrusted)
            .diagnostics
            .iter()
            .all(|issue| issue.state != DiagnosticState::Problem)
    );
    f.home(".codex/config.toml", &trust("trusted"));
    f.home(project_config, "model = \"project\"\n");
    let recovered = scan(&f.roots);
    assert!(view(&recovered).diagnostics.is_empty());
    let recovered = settings(&recovered);
    assert!(recovered.unresolved.is_empty());
    assert_eq!(
        recovered
            .merged
            .iter()
            .find(|key| key.key == "model")
            .unwrap()
            .value
            .as_ref()
            .unwrap()
            .text,
        "project"
    );

    std::fs::remove_file(f.path(project_config)).unwrap();
    assert!(settings(&scan(&f.roots)).unresolved.is_empty());
    std::fs::create_dir(f.path(project_config)).unwrap();
    assert_eq!(settings(&scan(&f.roots)).unresolved.len(), 1);
}

#[test]
fn domains_compare_hosts_but_keep_winning_spelling() {
    for table in [
        "permissions.dev.network.domains",
        "application.network.domains",
    ] {
        let f = Fixture::new();
        f.home(".codex/config.toml",&format!("default_permissions='dev'\n[projects.'{}']\ntrust_level='trusted'\n[permissions.dev]\nextends=':workspace'\n[{table}]\n'example.org.'='deny'\n'[::1]:80'='deny'",f.path("app").display()));
        f.home(
            "app/.codex/config.toml",
            &format!("[{table}]\n' EXAMPLE.org:80 '='allow'\n'::1'='allow'"),
        );
        let result = scan(&f.roots);
        let setup = &result
            .report()
            .tools
            .iter()
            .find(|t| t.id == ToolId::Codex)
            .unwrap()
            .setups[0];
        let rows = &setup.projects[0].settings.as_ref().unwrap().merged;
        let entries: Vec<_> = rows
            .iter()
            .flat_map(|m| m.value.as_ref())
            .flat_map(|v| &v.entries)
            .filter(|e| matches!(e.text.as_str(), "allow" | "deny"))
            .collect();
        assert_eq!(entries.len(), 2, "{entries:?}");
        assert!(entries.iter().all(|entry| entry.text == "allow"));
        assert!(
            entries
                .iter()
                .any(|entry| entry.name.as_deref() == Some(" EXAMPLE.org:80 "))
        );
    }
}
