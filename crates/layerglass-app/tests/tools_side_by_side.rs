//! Checks selection, sources, search, and access revocation with isolated installations and
//! temporary projects using the same snapshot as the window.
mod test_mac;
use layerglass_core::{
    model::{Detail, Language, ToolId, declaration::State},
    rules, search,
};
use test_mac::Mac;

const CLI_MANIFEST: &str = ".npm-global/lib/node_modules/@opencode/cli/package.json";
const CLI_PACKAGE: &str = r#"{"name":"@opencode/cli","version":"2.1.0"}"#;

/// Creates a desktop bundle, a command pointing to it, and a standalone CLI side by side. Only the
/// standalone CLI uses tui.json.
fn with_open_code_clients() -> Mac {
    let mac = Mac::new();
    mac.home("Applications/OpenCode.app/Contents/Info.plist",
        r#"<plist version="1.0"><dict><key>CFBundleExecutable</key><string>OpenCode</string><key>CFBundleShortVersionString</key><string>1.2.3</string></dict></plist>"#);
    mac.home(
        "Applications/OpenCode.app/Contents/MacOS/OpenCode",
        "fixture",
    );
    std::fs::create_dir_all(mac.path(".local/bin")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(
        mac.path("Applications/OpenCode.app/Contents/MacOS/OpenCode"),
        mac.path(".local/bin/opencode"),
    )
    .unwrap();
    mac.home(CLI_MANIFEST, CLI_PACKAGE);
    mac.home(
        ".config/opencode/tui.json",
        r#"{"theme":"distinctterminal"}"#,
    );
    mac.home(".config/opencode/opencode.json", "{}");
    mac
}

#[test]
fn client_switch_rebuilds_the_index_and_revokes_the_previous_window_snapshot() {
    let mac = with_open_code_clients();
    let core = mac.core();
    let first = core.scan().unwrap();
    let other = mac.core().scan().unwrap();
    let clients = first
        .setup_view(vec![])
        .installations
        .into_iter()
        .find(|h| h.name == "OpenCode")
        .unwrap()
        .clients;
    assert_eq!(clients.len(), 2);
    #[cfg(unix)]
    assert!(clients[0].linked_command);
    let tool = ToolId::try_from("openCode".to_owned()).unwrap();
    assert!(core.select_client(tool, "forged".into()).is_err());
    let original = first
        .report()
        .files
        .iter()
        .find(|f| f.name == "opencode.json")
        .unwrap()
        .id
        .clone();
    assert!(first.report().files.iter().all(|f| f.name != "tui.json"));
    let cli = core.select_client(tool, clients[1].id.clone()).unwrap();
    assert!(first.read_file(original.clone(), Some(tool)).is_err());
    assert!(other.read_file(original, Some(tool)).is_ok());
    let report = cli.report();
    let current = report.tools.iter().find(|t| t.id == tool).unwrap();
    assert_eq!(current.version.as_deref(), Some("2.1.0"));
    let file = report.files.iter().find(|f| f.name == "tui.json").unwrap();
    assert!(cli.read_file(file.id.clone(), Some(ToolId::Codex)).is_err());
    let chosen = vec![current.setups[0].id.clone()];
    assert_eq!(
        cli.search_text(chosen, vec!["distinctterminal".into()])
            .len(),
        1
    );
    std::fs::remove_file(mac.path(CLI_MANIFEST)).unwrap();
    let restored = core.scan().unwrap();
    assert!(restored.report().files.iter().all(|f| f.name != "tui.json"));
    assert!(cli.read_file(file.id.clone(), Some(tool)).is_err());
    mac.home(CLI_MANIFEST, CLI_PACKAGE);
    let reinstalled = core.scan().unwrap();
    assert!(
        reinstalled
            .report()
            .files
            .iter()
            .all(|f| f.name != "tui.json")
    );
}

#[test]
fn a_client_disappearing_after_discovery_is_not_selected_on_reinstall() {
    let mac = with_open_code_clients();
    let core = mac.core();
    let first = core.scan().unwrap();
    let tool = ToolId::try_from("openCode".to_owned()).unwrap();
    let cli = first
        .setup_view(vec![])
        .installations
        .into_iter()
        .find(|h| h.name == "OpenCode")
        .unwrap()
        .clients[1]
        .id
        .clone();
    std::fs::remove_file(mac.path(CLI_MANIFEST)).unwrap();
    assert!(core.select_client(tool, cli).is_err());
    mac.home(CLI_MANIFEST, CLI_PACKAGE);
    let next = core.scan().unwrap();
    assert!(next.report().files.iter().all(|f| f.name != "tui.json"));
}

#[test]
fn resuming_a_window_checks_client_ids_before_the_first_report_and_never_changes_other_windows() {
    let mac = with_open_code_clients();
    let prior = mac.core();
    let first = prior.scan().unwrap();
    let tool = ToolId::try_from("openCode".to_owned()).unwrap();
    let clients = first
        .setup_view(vec![])
        .installations
        .into_iter()
        .find(|h| h.name == "OpenCode")
        .unwrap()
        .clients;
    let cli = clients[1].id.clone();
    prior.select_client(tool, cli.clone()).unwrap();
    prior.retire();
    let resumed = prior.another_window([(tool, cli.clone())].into());
    let next = resumed.scan().unwrap();
    assert!(next.report().files.iter().any(|f| f.name == "tui.json"));
    assert!(
        mac.core()
            .scan()
            .unwrap()
            .report()
            .files
            .iter()
            .all(|f| f.name != "tui.json")
    );
    std::fs::remove_file(mac.path(CLI_MANIFEST)).unwrap();
    let missing = prior.another_window([(tool, cli)].into());
    assert!(
        missing
            .scan()
            .unwrap()
            .report()
            .files
            .iter()
            .all(|f| f.name != "tui.json")
    );
    mac.home(CLI_MANIFEST, CLI_PACKAGE);
    assert!(
        missing
            .scan()
            .unwrap()
            .report()
            .files
            .iter()
            .all(|f| f.name != "tui.json")
    );
}

#[test]
fn project_mcp_search_keeps_declarations_separate_and_matches_only_masked_text() {
    let mac = Mac::new();
    mac.home(
        ".kimi-code/mcp.json",
        r#"{"mcpServers":{"docs":{"command":"reader","env":{"TOKEN":"never-export-token"}}}}"#,
    );
    mac.home(
        "repo/.kimi-code/mcp.json",
        r#"{
    "mcpServers":{
      "docs":{"enabled":false}
    }}"#,
    );
    // Kimi reads project servers only after it trusts the project. Disable that check here.
    mac.home(
        ".kimi-code/config.toml",
        "[workspace]\nrequire_trust = false\n",
    );
    let core = mac.core();
    let tool = ToolId::try_from("kimiCode".to_owned()).unwrap();
    let opened = core
        .preview_project(mac.path("repo").display().to_string())
        .unwrap();
    let scan = opened.snapshot;
    let report = scan.report();
    let setup = &report.tools.iter().find(|t| t.id == tool).unwrap().setups[0];
    let personal = setup
        .kinds
        .iter()
        .flat_map(|k| &k.items)
        .find(|i| i.name == "docs")
        .unwrap();
    assert!(matches!(&personal.detail,Detail::Declaration(d) if d.state==State::Selected));
    let view = rules::project_view(&report, &[], tool, &opened.project)
        .unwrap()
        .0;
    let local = view
        .kinds
        .iter()
        .flat_map(|k| &k.items)
        .find(|i| i.name == "docs" && i.file != personal.file)
        .unwrap();
    assert_eq!(local.lines.unwrap().from, 3);
    assert!(
        matches!(&local.detail, Detail::Declaration(d) if d.state==State::Disabled && d.relations.first().map(|r| &r.file) == Some(&personal.file))
    );
    let select = search::SearchSelection {
        shown: &[],
        range: search::SearchRange::Project(&opened.project),
    };
    let rows = select.rank(
        &report,
        &search::read_query("kimi mcp docs"),
        &[],
        Some(tool),
        Language::Zh,
        &|| false,
    );
    assert_eq!(
        rows.iter()
            .flat_map(|g| &g.results)
            .filter(|r| r.title == "docs" && r.tool == tool)
            .count(),
        2
    );
    let text = scan
        .read_file(personal.file.clone(), Some(tool))
        .unwrap()
        .text;
    assert!(!text.contains("never-export-token"));
    assert!(
        scan.search_text(vec![setup.id.clone()], vec!["never-export-token".into()])
            .is_empty()
    );
    assert!(!format!("{report:?}").contains("never-export-token"));
    let session = scan.setup_view(vec![]).preview.unwrap();
    core.close_preview(session).unwrap();
    assert!(scan.read_file(local.file.clone(), Some(tool)).is_err());
    let again = core
        .preview_project(mac.path("repo").display().to_string())
        .unwrap();
    assert!(
        again
            .snapshot
            .read_file(local.file.clone(), Some(tool))
            .is_err()
    );
}
