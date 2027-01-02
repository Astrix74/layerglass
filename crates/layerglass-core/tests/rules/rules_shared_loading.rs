//! Sharing indicators reflect the items and references the current configuration actually loads.
#![allow(clippy::disallowed_methods)]

use crate::fixtures::Fixture;
use layerglass_core::{rules::shared_with, scan};

#[test]
fn only_the_effective_status_line_command_shares_a_script_with_codex() {
    for (local, expected) in [
        (r#"{"padding":2}"#, true),
        (r#"{"command":"echo changed"}"#, false),
    ] {
        let f = Fixture::new();
        let path = f.home("shared/script.sh", "#!/bin/sh\n");
        f.home(
            ".claude/settings.json",
            &serde_json::json!({"statusLine":{"type":"command","command":path}}).to_string(),
        );
        f.home(
            "project/.claude/settings.json",
            &format!(r#"{{"statusLine":{local}}}"#),
        );
        f.home(".claude.json", &serde_json::json!({"projects": {f.path("project").to_str().unwrap(): {"lastSessionId":"test","hasTrustDialogAccepted":true}}}).to_string());
        f.home(
            ".codex/config.toml",
            &format!(
                "notify = [{:?}]\n[projects.{:?}]\ntrust_level = \"trusted\"\n",
                path.to_str().unwrap(),
                f.path("project")
            ),
        );
        let s = scan(&f.roots);
        let project = &s.report().tools[0].setups[0].projects[0];
        assert!(!shared_with(s.report(), &[], None).is_empty());
        assert_eq!(
            !shared_with(s.report(), &[], Some(&project.id)).is_empty(),
            expected
        );
    }
}

#[test]
fn command_arguments_stay_visible_without_counting_as_shared_reads() {
    for executed in [false, true] {
        let f = Fixture::new();
        let path = f.home("shared/script.sh", "#!/bin/sh\necho fixture\n");
        let command = if executed {
            serde_json::json!({"type": "command", "command": path})
        } else {
            serde_json::json!({"type": "command", "command": "echo", "args": [path]})
        };
        f.home(
            ".claude/settings.json",
            &serde_json::json!({"hooks": {"Stop": [{"hooks": [command]}]}}).to_string(),
        );
        let notify = if executed {
            format!("notify = [{:?}]\n", path.to_str().expect("path"))
        } else {
            format!("notify = [\"echo\", {:?}]\n", path.to_str().expect("path"))
        };
        f.home(".codex/config.toml", &notify);
        let s = scan(&f.roots);
        assert_eq!(!shared_with(s.report(), &[], None).is_empty(), executed);
        assert!(
            s.report()
                .files
                .iter()
                .any(|file| file.path.ends_with("shared/script.sh"))
        );
    }
}

#[test]
fn only_the_first_four_import_levels_count_as_shared_reads() {
    for hops in [4, 5] {
        let f = Fixture::new();
        f.home(".claude/CLAUDE.md", "@one.md\n");
        f.home(".claude/one.md", "@two.md\n");
        f.home(".claude/two.md", "@three.md\n");
        f.home(
            ".claude/three.md",
            if hops == 4 {
                "@../.codex/AGENTS.md\n"
            } else {
                "@four.md\n"
            },
        );
        f.home(".claude/four.md", "@../.codex/AGENTS.md\n");
        f.home(".codex/AGENTS.md", "# Instructions\n");
        f.home(".codex/config.toml", "model = \"fixture\"\n");
        let s = scan(&f.roots);
        assert_eq!(!shared_with(s.report(), &[], None).is_empty(), hops == 4);
    }
}

#[test]
fn a_disabled_skill_does_not_count_as_a_shared_reader() {
    for enabled in [false, true] {
        let f = Fixture::new();
        let skill = f.home(
            "shared/skill/SKILL.md",
            "---\nname: fixture\ndescription: Fixture.\n---\n",
        );
        let folder = skill.parent().expect("folder");
        f.link(folder, ".claude/skills/fixture");
        let codex = f.link(folder, ".agents/skills/fixture");
        f.home(
            ".codex/config.toml",
            &format!(
                "[[skills.config]]\npath = {:?}\nenabled = {enabled}\n",
                codex.join("SKILL.md").to_str().expect("path")
            ),
        );
        let s = scan(&f.roots);
        assert_eq!(!shared_with(s.report(), &[], None).is_empty(), enabled);
        let relations = layerglass_core::rules::setup_relations(s.report(), &[]);
        let source = relations
            .sources
            .iter()
            .find(|source| source.entries.iter().any(|e| e.item.is_some()))
            .expect("the shared skill keeps both paths");
        assert_eq!(source.applicable, enabled);
        assert_eq!(source.entries.len(), 2);
        assert_eq!(
            source.entries.iter().filter(|entry| entry.selected).count(),
            if enabled { 2 } else { 1 }
        );
        assert!(source.entries.iter().all(|e| e.item.is_some()));
    }
}

#[test]
fn a_disabled_hook_keeps_its_script_without_claiming_it_is_read() {
    for disabled in [false, true] {
        let f = Fixture::new();
        let path = f.home("shared/script.sh", "#!/bin/sh\necho fixture\n");
        f.home(
            ".claude/settings.json",
            &serde_json::json!({
                "disableAllHooks": disabled,
                "hooks": {"Stop": [{"hooks": [{"type": "command", "command": path}]}]}
            })
            .to_string(),
        );
        f.home(
            ".codex/config.toml",
            &format!("notify = [{:?}]\n", path.to_str().expect("path")),
        );
        let s = scan(&f.roots);
        assert_eq!(!shared_with(s.report(), &[], None).is_empty(), !disabled);
    }
}

#[test]
fn overridden_instruction_file_in_codex_is_not_shared_in_the_project() {
    let f = Fixture::new();
    f.home(".claude/CLAUDE.md", "@../shared.md");
    // Keep evidence of the project for both tools so the test isolates the effect of overrides.
    f.home(".claude.json", &serde_json::json!({"projects": {f.path("project").to_str().unwrap(): {"hasTrustDialogAccepted":true}}}).to_string());
    let first = f.home("shared.md", "global");
    let second = f.home("project/local.md", "project");
    f.home(
        ".codex/config.toml",
        &format!(
            "model_instructions_file = {:?}\n[projects.{:?}]\ntrust_level = \"trusted\"\n",
            first,
            f.path("project")
        ),
    );
    f.home(
        "project/.codex/config.toml",
        &format!("model_instructions_file = {second:?}\n"),
    );
    f.home("project/.git/HEAD", "ref: refs/heads/main\n");
    let s = scan(&f.roots);
    let report = s.report();
    let setup = &report.tools[1].setups[0];
    let project = &setup.projects[0];
    assert!(!shared_with(report, &[], None).is_empty());
    assert!(shared_with(report, &[], Some(&project.id)).is_empty());
    let view = layerglass_core::rules::project_configuration(report, setup, project);
    for (path, idle) in [("shared.md", true), ("local.md", false)] {
        let source = report
            .files
            .iter()
            .find(|file| file.path.ends_with(path))
            .unwrap();
        assert_eq!(
            view.files
                .iter()
                .find(|f| f.file == source.id)
                .unwrap()
                .idle,
            idle
        );
    }
}

#[test]
fn a_global_reader_without_project_evidence_is_not_a_project_reader() {
    let f = Fixture::new();
    let path = f.home("shared/script.sh", "#!/bin/sh\n");
    f.home(
        ".claude/settings.json",
        &serde_json::json!({"statusLine":{"type":"command","command":path}}).to_string(),
    );
    f.home("project/CLAUDE.md", "instructions");
    f.home(".claude.json", &serde_json::json!({"projects": {f.path("project").to_str().unwrap(): {"hasTrustDialogAccepted":true}}}).to_string());
    f.home(".codex/config.toml", &format!("notify = [{:?}]\n", path));
    let s = scan(&f.roots);
    let report = s.report();
    let project = &report.tools[0].setups[0].projects[0];
    assert!(!shared_with(report, &[], None).is_empty());
    assert!(shared_with(report, &[], Some(&project.id)).is_empty());

    let local = layerglass_core::rules::setup_relations(report, &[]);
    assert!(local.sources.iter().any(|g| g.applicable));
    let (configuration, relations) =
        layerglass_core::rules::project_view(report, &[], report.tools[0].id, &project.id).unwrap();
    assert!(!configuration.kinds.is_empty());
    assert!(relations.sources.is_empty());
}

#[test]
fn an_invalid_transport_cannot_share_an_executable() {
    for valid in [false, true] {
        let f = Fixture::new();
        let path = f.home("shared/script.sh", "#!/bin/sh\n");
        f.home(
            ".claude/settings.json",
            &serde_json::json!({"statusLine":{"type":"command","command":path}}).to_string(),
        );
        let extra = if valid {
            ""
        } else {
            "url='https://example.org/mcp'\n"
        };
        f.home(
            ".codex/config.toml",
            &format!("[mcp_servers.demo]\ncommand={path:?}\n{extra}"),
        );
        let s = scan(&f.roots);
        assert_eq!(!shared_with(s.report(), &[], None).is_empty(), valid);
    }
}

#[test]
fn an_invalid_skill_stays_visible_without_counting_as_shared() {
    let f = Fixture::new();
    let path = f.home("shared/bad/SKILL.md", "---\nname: bad\n---\n");
    let dir = path.parent().unwrap();
    f.link(dir, ".claude/skills/bad");
    f.link(dir, ".agents/skills/bad");
    f.home(".codex/config.toml", "# fixture\n");
    let s = scan(&f.roots);
    assert!(shared_with(s.report(), &[], None).is_empty());
}
