use super::*;

#[test]
fn a_preview_is_ephemeral_untrusted_and_not_reused_after_replacement() {
    let mac = Mac::new();
    mac.home(".claude/settings.json", "{}");
    mac.home(".codex/config.toml", "# user\n");
    mac.home("outside/CLAUDE.md", "Hello\n");
    mac.home("outside/.codex/config.toml", "model='project'\n");
    let core = mac.core();
    assert!(core.scan().unwrap().project_rows(Vec::new()).is_empty());
    for path in [
        mac.path(""),
        mac.path("missing"),
        mac.path("outside/CLAUDE.md"),
    ] {
        assert!(core.preview_project(path.display().to_string()).is_err());
    }
    let preview = core
        .preview_project(mac.path("outside").display().to_string())
        .unwrap();
    let rows = preview.snapshot.project_rows(Vec::new());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, preview.project);
    assert_eq!(rows[0].tools.len(), 2);
    assert!(
        rows[0]
            .tools
            .iter()
            .all(|t| !t.used && t.trust != Some(true))
    );
    let light = preview.snapshot.window_report().unwrap();
    for tool in light
        .tools
        .iter()
        .filter(|t| rows[0].tools.iter().any(|entry| entry.tool == t.id))
    {
        let p = &tool.setups[0].projects[0];
        assert!(p.preview && p.kinds.is_empty() && p.settings.is_none() && p.restated.is_empty());
        assert!(
            preview
                .snapshot
                .project_view(tool.id, p.id.clone(), vec![])
                .is_ok()
        );
    }
    assert_eq!(core.scan().unwrap().project_rows(vec![]).len(), 1);
    assert!(mac.core().scan().unwrap().project_rows(vec![]).is_empty());
    assert!(!mac.data.join("added-folders.json").exists());
    std::fs::rename(mac.path("outside"), mac.path("previous")).unwrap();
    mac.home("outside/CLAUDE.md", "Replacement\n");
    assert!(core.scan().unwrap().project_rows(vec![]).is_empty());
}

#[test]
fn preview_and_recorded_project_agree_on_trailing_separators() {
    let mac = Mac::new();
    mac.home(".claude/settings.json", "{}");
    mac.home("work/CLAUDE.md", "first");
    let path = mac.path("work");
    let recorded = format!("{}/", path.display());
    mac.home(
        ".claude.json",
        &format!(r#"{{"projects":{{"{recorded}":{{"hasTrustDialogAccepted":true}}}}}}"#),
    );
    let core = mac.core();
    let selected = core.preview_project(path.display().to_string()).unwrap();
    let view = selected.snapshot.setup_view(vec![]);
    let session = view.preview.unwrap();
    assert_eq!(view.projects.len(), 1);
    assert_eq!(view.projects[0].id, session.project);
    let closed = core.close_preview(session).unwrap().setup_view(vec![]);
    assert_eq!(closed.projects.len(), 1);
    assert!(!closed.projects[0].preview);
}

#[test]
fn an_old_close_button_cannot_end_a_reopened_path() {
    let mac = Mac::new();
    mac.home(".claude/settings.json", "{}");
    mac.home("work/CLAUDE.md", "first");
    let core = mac.core();
    let open = || {
        core.preview_project(mac.path("work").display().to_string())
            .unwrap()
    };
    let first = open();
    let old = first.snapshot.setup_view(vec![]).preview.unwrap();
    assert_eq!(
        core.scan().unwrap().setup_view(vec![]).preview.as_ref(),
        Some(&old)
    );
    std::fs::rename(mac.path("work"), mac.path("moved")).unwrap();
    mac.home("work/CLAUDE.md", "second");
    let next = open();
    let current = next.snapshot.setup_view(vec![]).preview.unwrap();
    assert_eq!(old.project, current.project);
    assert_ne!(old.generation, current.generation);
    assert!(first.snapshot.setup_view(vec![]).preview.is_none());
    assert!(core.close_preview(old).is_err());
    assert_eq!(
        core.scan().unwrap().setup_view(vec![]).preview.as_ref(),
        Some(&current)
    );
    assert!(
        core.close_preview(current)
            .unwrap()
            .setup_view(vec![])
            .preview
            .is_none()
    );
}

#[test]
fn failed_replacement_preserves_access_and_close_revokes_old_snapshots() {
    let mac = Mac::new();
    mac.home(".claude/settings.json", "{}");
    for folder in ["first", "next"] {
        mac.home(&format!("{folder}/CLAUDE.md"), "previewneedle");
    }
    let core = mac.core();
    let open = |name| core.preview_project(mac.path(name).display().to_string());
    let first = open("first").unwrap();
    let session = first.snapshot.setup_view(vec![]).preview.unwrap();
    let file = file_id(&first.snapshot.report(), "~/first/CLAUDE.md");
    assert!(first.snapshot.project_rows(vec![])[0].preview);
    assert!(open("missing").is_err());
    assert!(first.snapshot.read_file(file.clone(), None).is_ok());
    let refreshed = core.scan().unwrap();
    let next = open("next").unwrap();
    assert!(core.close_preview(session).is_err());
    for old in [first.snapshot, refreshed] {
        assert!(old.read_file(file.clone(), None).is_err());
        assert!(old.file_page(file.clone(), 0, true).is_err());
        assert!(old.file_preview(file.clone()).is_err());
    }
    let file = file_id(&next.snapshot.report(), "~/next/CLAUDE.md");
    let query = || {
        next.snapshot.search(
            layerglass_app::read_query("CLAUDE".into()),
            vec![],
            None,
            layerglass_core::model::Language::En,
            vec![],
        )
    };
    assert!(next.snapshot.read_file(file.clone(), None).is_ok());
    assert!(!query().is_empty());
    let session = next.snapshot.setup_view(vec![]).preview.unwrap();
    let closed = core.close_preview(session).unwrap();
    assert!(closed.project_rows(vec![]).is_empty());
    assert!(query().is_empty());
    assert!(next.snapshot.read_file(file.clone(), None).is_err());
    assert!(closed.read_file(file, None).is_err());
    assert!(core.scan().unwrap().project_rows(vec![]).is_empty());
}

#[test]
fn closing_a_preview_keeps_an_independent_trusted_project() {
    let mac = Mac::new();
    mac.home(
        ".codex/config.toml",
        &format!(
            "[projects.'{}']\ntrust_level = 'trusted'\n",
            mac.path("work").display()
        ),
    );
    mac.home("work/AGENTS.md", "instructions");
    let core = mac.core();
    let preview = core
        .preview_project(mac.path("work").display().to_string())
        .unwrap();
    let id = preview.project;
    let session = preview.snapshot.setup_view(vec![]).preview.unwrap();
    let rows = core.close_preview(session).unwrap().project_rows(vec![]);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, id);
    assert!(!rows[0].preview);
    assert_eq!(rows[0].tools[0].trust, Some(true));
}

#[test]
fn a_directory_replaced_during_tool_discovery_cannot_publish_new_content() {
    let mac = std::sync::Arc::new(Mac::new());
    struct Replacement(std::sync::Arc<Mac>);
    impl layerglass_app::ScanProgress for Replacement {
        fn found_tools(&self, _: Vec<layerglass_core::model::ToolHeading>) {
            std::fs::rename(self.0.path("outside"), self.0.path("previous")).unwrap();
            self.0.home("outside/CLAUDE.md", "unrelated");
        }
    }
    mac.home(".claude/settings.json", "{}");
    mac.home("outside/CLAUDE.md", "initial");
    let core = mac.core();
    let old = core
        .preview_project(mac.path("outside").display().to_string())
        .unwrap();
    let report = core
        .scan_reporting(std::sync::Arc::new(Replacement(mac)))
        .unwrap();
    assert!(report.project_rows(vec![]).is_empty());
    assert!(old.snapshot.project_rows(vec![]).is_empty());
    assert!(
        !report
            .report()
            .files
            .iter()
            .any(|f| f.path.contains("outside"))
    );
}

#[test]
fn rejecting_a_replacement_revokes_an_expired_preview_even_without_a_watcher() {
    let mac = Mac::new();
    mac.home(".codex/config.toml", "");
    mac.home("work/AGENTS.md", "temporary");
    let core = mac.core();
    let old = core
        .preview_project(mac.path("work").display().to_string())
        .unwrap();
    let rejected = || core.preview_project(mac.path("missing").display().to_string());
    assert!(rejected().is_err());
    assert!(
        core.update(vec![])
            .unwrap()
            .snapshot
            .setup_view(vec![])
            .preview
            .is_some()
    );
    std::fs::rename(mac.path("work"), mac.path("moved")).unwrap();
    assert!(rejected().is_err());
    let current = core.update(vec![]).unwrap().snapshot;
    assert!(current.setup_view(vec![]).preview.is_none());
    assert!(current.project_rows(vec![]).is_empty());
    assert!(old.snapshot.project_rows(vec![]).is_empty());
    std::fs::rename(mac.path("moved"), mac.path("work")).unwrap();
    assert!(core.scan().unwrap().project_rows(vec![]).is_empty());
}

#[test]
fn losing_the_last_tool_revokes_a_preview_without_a_navigation_row() {
    let mac = Mac::new();
    mac.home(".codex/config.toml", "");
    mac.home("work/AGENTS.md", "test");
    let core = mac.core();
    let old = core
        .preview_project(mac.path("work").display().to_string())
        .unwrap();
    std::fs::rename(mac.path(".codex"), mac.path("moved")).unwrap();
    assert!(core.scan().unwrap().project_rows(vec![]).is_empty());
    assert!(old.snapshot.project_rows(vec![]).is_empty());
    mac.home(".codex/config.toml", "");
    assert!(core.scan().unwrap().project_rows(vec![]).is_empty());
}

#[test]
fn moving_the_preview_away_revokes_pending_search_even_if_the_same_directory_returns() {
    let mac = Mac::new();
    mac.home(".claude/settings.json", "{}");
    mac.home("work/CLAUDE.md", "needle");
    let core = mac.core();
    let preview = core
        .preview_project(mac.path("work").display().to_string())
        .unwrap();
    let snapshot = preview.snapshot;
    let file = file_id(&snapshot.report(), "~/work/CLAUDE.md");
    let pending = layerglass_app::FileSearch::new()
        .prepare(
            snapshot.clone(),
            layerglass_app::read_query("CLAUDE".into()),
            None,
            layerglass_core::model::Language::En,
            vec![],
        )
        .unwrap();
    assert!(!pending.names().is_empty());
    std::fs::rename(mac.path("work"), mac.path("away")).unwrap();
    let page = pending.complete();
    assert!(page.groups.is_empty());
    assert!(page.changed_files);
    assert!(pending.names().is_empty());
    std::fs::rename(mac.path("away"), mac.path("work")).unwrap();
    assert!(snapshot.read_file(file, None).is_err());
    assert!(core.scan().unwrap().project_rows(vec![]).is_empty());
}

#[test]
fn retired_preview_cannot_read_a_reopened_project_or_revoke_its_new_access() {
    let mac = Mac::new();
    mac.home(".claude/settings.json", "{}");
    mac.home("example/CLAUDE.md", "example");
    let path = mac.path("example").display().to_string();
    let old = mac.core();
    let prior = old.preview_project(path.clone()).unwrap().snapshot;
    let id = file_id(&prior.report(), "~/example/CLAUDE.md");
    old.retire();
    assert!(prior.read_file(id, None).is_err());
    let next = mac.core();
    let fresh = next.preview_project(path).unwrap().snapshot;
    old.finish_watching();
    let file = file_id(&fresh.report(), "~/example/CLAUDE.md");
    assert!(fresh.read_file(file, None).is_ok());
}

#[test]
fn project_only_opencode_is_discovered_without_lending_its_files_to_the_local_page() {
    let mac = Mac::new();
    mac.home("work/opencode.json", "{}");
    let core = mac.core();
    let home = core.scan().unwrap().setup_view(vec![]);
    assert!(
        !home
            .installations
            .iter()
            .any(|record| record.project_configuration)
    );
    let project = core
        .preview_project(mac.path("work").display().to_string())
        .unwrap();
    let view = project.snapshot.setup_view(vec![]);
    assert!(view.installations.iter().any(|item| item.name == "OpenCode"
        && item.project_configuration
        && !item.installed
        && !item.has_configuration));
    let session = view.preview.unwrap();
    let report = project.snapshot.report();
    let tool = report
        .tools
        .iter()
        .find(|t| layerglass_core::tool_name(t.id) == "OpenCode")
        .unwrap();
    let file = report
        .files
        .iter()
        .find(|f| f.path.ends_with("/work/opencode.json"))
        .unwrap();
    assert!(tool.setups[0].files.iter().all(|f| f.file != file.id));
    assert!(
        tool.setups[0].projects[0]
            .files
            .iter()
            .any(|f| f.file == file.id)
    );
    assert!(
        project
            .snapshot
            .read_file(file.id.clone(), Some(tool.id))
            .is_ok()
    );
    let fresh = core.close_preview(session).unwrap();
    assert!(fresh.project_rows(vec![]).is_empty());
    assert!(
        project
            .snapshot
            .read_file(file.id.clone(), Some(tool.id))
            .is_err()
    );
    assert!(fresh.read_file(file.id.clone(), Some(tool.id)).is_err());
}

#[test]
fn preview_uses_the_same_repository_boundary_as_kimi_and_opencode_sources() {
    let mac = Mac::new();
    mac.home("repo/.git/HEAD", "ref: refs/heads/main");
    mac.home("repo/.kimi-code/AGENTS.md", "rules");
    mac.home("repo/opencode.json", "{}");
    mac.home("repo/nested/.zcode/mcp.json", "{}");
    let core = mac.core();
    let project = core
        .preview_project(mac.path("repo/nested").display().to_string())
        .unwrap();
    let view = project.snapshot.setup_view(vec![]);
    for (tool, path) in [
        ("Kimi Code", "repo/.kimi-code/AGENTS.md"),
        ("OpenCode", "repo/opencode.json"),
    ] {
        assert!(
            view.installations
                .iter()
                .any(|row| row.name == tool && row.project_configuration)
        );
        let report = project.snapshot.report();
        let selected = report
            .tools
            .iter()
            .find(|t| layerglass_core::tool_name(t.id) == tool)
            .unwrap();
        let file = report
            .files
            .iter()
            .find(|f| f.path.ends_with(path))
            .unwrap();
        assert!(
            selected.setups[0].projects[0]
                .files
                .iter()
                .any(|f| f.file == file.id)
        );
    }
}

#[test]
fn a_moved_preview_invalidates_both_views_before_any_file_read() {
    for project_first in [true, false] {
        let mac = Mac::new();
        mac.home(".claude/settings.json", "{}");
        mac.home("repo/CLAUDE.md", "# beforemove");
        let core = mac.core();
        let p = core
            .preview_project(mac.path("repo").display().to_string())
            .unwrap();
        let snapshot = p.snapshot;
        let tool = snapshot.project_rows(vec![])[0].tools[0].tool;
        std::fs::rename(mac.path("repo"), mac.path("moved")).unwrap();
        if project_first {
            assert!(matches!(
                snapshot.project_view(tool, p.project, vec![]),
                Err(LayerglassError::NotScanned)
            ));
        }
        let setup = snapshot.setup_view(vec![]);
        assert!(setup.preview.is_none() && setup.projects.is_empty() && setup.scopes.is_empty());
    }
}
