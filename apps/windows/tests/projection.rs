//! Both native frontends use the core to mask and scope the same temporary configuration.
#[path = "../src/scope.rs"]
mod scope;
#[path = "projection/states.rs"]
mod states;
#[path = "../src/view.rs"]
mod view;

use layerglass_core::{ReadScope, Roots, model::ToolId, scan};
use scope::{Scope, ScopeTools};
use std::fs;

fn fixture() -> (tempfile::TempDir, Roots, ReadScope) {
    #[cfg(unix)]
    let scope = ReadScope::new(Some(vec![layerglass_core::MountedVolume {
        path: b"/".to_vec(),
        flags: layerglass_core::LOCAL_VOLUME_FLAG,
    }]));
    #[cfg(windows)]
    let scope = ReadScope::windows();
    let tmp = tempfile::tempdir().unwrap();
    let roots = Roots {
        home: tmp.path().join("home"),
        system: tmp.path().join("system"),
        added: vec![],
        user_name: None,
    };
    for dir in [
        roots.system.clone(),
        roots.home.join(".claude"),
        roots.home.join(".codex"),
    ] {
        fs::create_dir_all(dir).unwrap();
    }
    fs::write(roots.home.join(".claude/settings.json"), "{").unwrap();
    fs::write(roots.home.join(".codex/config.toml"),
        "[mcp_servers.docs]\nurl = 'https://example.org/mcp'\nhttp_headers = { tenant = 'private-fixture-value' }\n").unwrap();
    (tmp, roots, scope)
}

#[test]
fn tool_switch_keeps_diagnostics_and_sources_scoped() {
    let (_tmp, roots, _scope) = fixture();
    let snapshot = scan(&roots);
    let claude = view::pages(snapshot.report(), ToolId::ClaudeCode, None, true);
    let codex = view::pages(snapshot.report(), ToolId::Codex, None, false);
    assert!(
        claude[0]
            .rows
            .iter()
            .any(|r| r.detail == "无法读取服务商信息")
    );
    assert_eq!(claude[1].title, "健康检查");
    assert!(!claude[1].rows.is_empty());
    assert_eq!(codex[1].title, "Health");
    assert!(codex[1].rows.is_empty());
    assert!(view::pages(snapshot.report(), ToolId::Codex, Some("unknown"), false).is_empty());
    assert!(
        !claude
            .iter()
            .flat_map(|p| &p.rows)
            .any(|r| r.title.starts_with("docs · "))
    );
    let row = codex
        .iter()
        .flat_map(|p| &p.rows)
        .find(|r| r.title.starts_with("docs · "))
        .unwrap();
    assert!(row.detail.contains("example.org"));
    let (tool, id) = row.file.as_ref().unwrap();
    assert_eq!(*tool, ToolId::Codex);
    let file = snapshot.read_file_for_tool(id, Some(*tool)).unwrap();
    assert!(view::file_text(&file, false).contains("mcp_servers.docs"));
    assert!(!file.text.contains("private-fixture-value"));
    for row in codex.iter().flat_map(|page| &page.rows) {
        assert!(!row.detail.contains("private-fixture-value"));
        assert!(!row.title.contains("private-fixture-value"));
    }
}

#[test]
fn project_picker_and_details_resolve_the_same_tool_after_scope_changes() {
    let (_tmp, roots, _scope) = fixture();
    let project = roots.home.join("codex-only");
    fs::create_dir(&project).unwrap();
    fs::write(
        roots.home.join(".codex/config.toml"),
        format!(
            "openai_base_url = \"https://personal.invalid/v1\"\n[projects.'{}']\ntrust_level = \"trusted\"\n",
            project.display()
        ),
    )
    .unwrap();
    let snapshot = scan(&roots);
    let report = snapshot.report();
    let rows = layerglass_core::rules::project_rows(report, &[]);
    assert_eq!(rows.len(), 1);
    let home = ScopeTools::for_scope(report, None, Some(ToolId::ClaudeCode));
    assert_eq!(home.tool(home.selected), Some(ToolId::ClaudeCode));
    let selected = ScopeTools::for_scope(report, rows.first(), home.tool(home.selected));
    assert_eq!(selected.choices, [ToolId::Codex]);
    assert_eq!(selected.tool(Some(1)), None);
    let tool = selected.tool(selected.selected).unwrap();
    assert_eq!(tool, ToolId::Codex);
    let personal_host = |project: Option<&str>| {
        view::pages(report, tool, project, false)[0]
            .rows
            .iter()
            .any(|row| row.detail.contains("personal.invalid"))
    };
    assert!(personal_host(None));
    assert!(!personal_host(Some(&rows[0].id)));
    assert!(personal_host(None));
    let back = ScopeTools::for_scope(report, None, Some(tool));
    assert_eq!(back.tool(back.selected), Some(ToolId::Codex));
    let previous = Scope::selected(&rows, Some(1)).unwrap();
    fs::rename(&project, roots.home.join("moved")).unwrap();
    let updated = scan(&roots);
    let next = layerglass_core::rules::project_rows(updated.report(), &[]);
    assert!(next.is_empty());
    assert_eq!(previous.index(&next), None);
    assert!(Scope::selected(&next, None).is_none());
    assert_eq!(Scope::Home.index(&next), Some(0));
}

#[test]
fn home_keeps_all_tools_even_when_no_installation_was_found() {
    let (_tmp, roots, _scope) = fixture();
    let snapshot = scan(&roots);
    let mut report = snapshot.report().clone();
    for tool in &mut report.tools {
        tool.status = layerglass_core::model::ToolStatus::NotFound;
        tool.setups.clear();
    }
    let home = ScopeTools::for_scope(&report, None, None);
    assert_eq!(home.choices, ToolId::supported().collect::<Vec<_>>());
    assert_eq!(home.tool(home.selected), Some(ToolId::ClaudeCode));
    report.tools[1].status = layerglass_core::model::ToolStatus::Installed;
    let home = ScopeTools::for_scope(&report, None, None);
    assert_eq!(home.tool(home.selected), Some(ToolId::Codex));
}

#[test]
fn preview_reuses_the_selected_directory_only_while_its_identity_matches() {
    use layerglass_core::{NoPreferences, PreviewDirectory, scan_with_preview};
    let (_tmp, roots, _scope) = fixture();
    assert!(PreviewDirectory::open(&roots.home, &roots).is_none());
    let project = roots.home.join("temporary");
    fs::create_dir(&project).unwrap();
    let selected = PreviewDirectory::open(&project, &roots).unwrap();
    let shown = || {
        let scan = scan_with_preview(
            &roots,
            std::sync::Arc::new(NoPreferences),
            Some(&selected),
            |_| {},
        );
        scan.report()
            .tools
            .iter()
            .flat_map(|t| &t.setups)
            .flat_map(|s| &s.projects)
            .any(|p| p.preview && p.id == selected.id())
    };
    assert!(shown());
    fs::write(project.join("CLAUDE.md"), "edited externally").unwrap();
    assert!(shown());
    #[cfg(unix)]
    {
        fs::rename(&project, roots.home.join("removed")).unwrap();
        fs::create_dir(&project).unwrap();
        assert!(!selected.is_current());
        assert!(!shown());
    }
    #[cfg(windows)]
    {
        // The system may prevent renaming a project while a directory handle is open. Either way, a
        // replacement at the same path must never inherit the original access grant.
        if fs::rename(&project, roots.home.join("removed")).is_ok() {
            fs::create_dir(&project).unwrap();
            assert!(!selected.is_current());
            assert!(!shown());
        } else {
            assert!(selected.is_current());
        }
    }
}

#[test]
fn failed_replacement_keeps_a_valid_preview_until_a_new_choice_is_ready() {
    let (_tmp, roots, _scope) = fixture();
    let first = roots.home.join("first");
    let second = roots.home.join("second");
    fs::create_dir(&first).unwrap();
    fs::create_dir(&second).unwrap();
    let initial = scope::load_scope(&roots, Some(first), None);
    assert!(!initial.unavailable);
    let initial = initial.snapshot.unwrap();
    let original = initial.preview.unwrap();
    assert_eq!(initial.focus, Some(original.id()));
    let denied = scope::load_scope(&roots, Some(roots.home.clone()), Some(original.clone()));
    assert!(denied.unavailable);
    assert!(
        denied.snapshot.is_none(),
        "an invalid selection must not replace the original snapshot"
    );
    assert!(initial.scan.access_current());
    let accepted = scope::load_scope(&roots, Some(second), Some(original.clone()));
    assert!(!accepted.unavailable);
    let next = accepted.snapshot.unwrap();
    let replacement = next.preview.unwrap();
    assert_eq!(next.focus, Some(replacement.id()));
    assert_ne!(replacement.id(), original.id());
    drop(original);
    assert!(!initial.scan.access_active());
    assert!(next.scan.access_current());
}

#[cfg(unix)]
#[test]
fn failed_replacement_does_not_keep_an_expired_directory() {
    let (_tmp, roots, _scope) = fixture();
    let project = roots.home.join("original");
    fs::create_dir(&project).unwrap();
    let first = scope::load_scope(&roots, Some(project.clone()), None)
        .snapshot
        .unwrap();
    fs::rename(&project, roots.home.join("moved")).unwrap();
    fs::create_dir(&project).unwrap();
    let failed = scope::load_scope(&roots, Some(roots.home.clone()), first.preview);
    assert!(failed.unavailable);
    let replacement = failed.snapshot.unwrap();
    assert!(!first.scan.access_active());
    assert!(!replacement.scan.has_preview());
    assert!(replacement.preview.is_none() && replacement.focus.is_none());
}

#[test]
fn unchecked_declarations_explain_loading_in_both_languages() {
    let (_tmp, roots, _scope) = fixture();
    // Whether a plugin runs depends on its entry point. The scan establishes only that the file
    // exists.
    let dir = roots.home.join(".config/opencode/plugins");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("demo.ts"), "export default {}").unwrap();
    let snapshot = scan(&roots);
    let tool = ToolId::try_from("openCode".to_owned()).unwrap();
    for (zh, status, reason) in [
        (true, "已声明", "已找到声明，尚未核对是否加载"),
        (
            false,
            "Declared",
            "Declaration found. Loading has not been checked.",
        ),
    ] {
        let pages = view::pages(snapshot.report(), tool, None, zh);
        assert!(
            pages
                .iter()
                .flat_map(|p| &p.rows)
                .any(|r| r.title.ends_with(status) && r.detail.contains(reason))
        );
    }
}

#[test]
fn file_based_conclusions_are_labelled_unless_selected() {
    let (_tmp, roots, _scope) = fixture();
    let config = roots.home.join(".config/opencode");
    for dir in ["skill/lint", "skills/lint", "skills/empty"] {
        fs::create_dir_all(config.join(dir)).unwrap();
        let body = if dir.ends_with("empty") { "" } else { "body" };
        fs::write(config.join(dir).join("SKILL.md"), body).unwrap();
    }
    fs::write(
        config.join("opencode.json"),
        r#"{"agents":{"plan":{"disabled":true}},"skills":["team"]}"#,
    )
    .unwrap();
    let snapshot = scan(&roots);
    let tool = ToolId::try_from("openCode".to_owned()).unwrap();
    for (zh, expected) in [
        (
            true,
            [
                "lint · 个人",
                "lint · 个人 · 被同名声明覆盖",
                "empty · 个人 · 声明有误",
                "plan · 个人 · 已禁用",
                "team · 个人 · 未确认",
            ],
        ),
        (
            false,
            [
                "lint · Personal",
                "lint · Personal · Overridden",
                "empty · Personal · Invalid declaration",
                "plan · Personal · Disabled",
                "team · Personal · Unconfirmed",
            ],
        ),
    ] {
        let pages = view::pages(snapshot.report(), tool, None, zh);
        let titles: Vec<_> = pages
            .iter()
            .flat_map(|p| &p.rows)
            .map(|r| r.title.as_str())
            .collect();
        for title in expected {
            assert!(titles.contains(&title), "{title}: {titles:?}");
        }
    }
}
