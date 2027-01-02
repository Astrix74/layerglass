//! The Claude Code project page must explain merge order, which source takes precedence, and the
//! original state of the fields for approving external imports.

use crate::fixtures::Fixture;
use layerglass_core::model::{Detail, KindId, MemoryOff, Setup, ToolId};
use layerglass_core::{Scan, rules, scan};
use serde_json::json;

/// Finds the fixture in the report by tool ID, independent of registry order.
fn setup(scan: &Scan) -> &Setup {
    &scan
        .report()
        .tools
        .iter()
        .find(|tool| tool.id == ToolId::ClaudeCode)
        .expect("Claude Code")
        .setups[0]
}

#[test]
fn local_fallback_chain_replaces_both_lower_layers_while_model_lists_keep_the_first_source() {
    let fixture = Fixture::new();
    let project = fixture.path("work/app");
    fixture.home(
        ".claude.json",
        &json!({"projects": {project.to_str().unwrap(): {"hasTrustDialogAccepted": true}}})
            .to_string(),
    );
    fixture.home(
        ".claude/settings.json",
        r#"{"availableModels":["user","shared"],"fallbackModel":["lower","first"]}"#,
    );
    fixture.home(
        "work/app/.claude/settings.json",
        r#"{"availableModels":["project","shared"],"fallbackModel":["middle","second"]}"#,
    );
    fixture.home(
        "work/app/.claude/settings.local.json",
        r#"{"availableModels":["shared","local","project"],"fallbackModel":["second","first"]}"#,
    );
    let scanned = scan(&fixture.roots);
    let report = scanned.report();
    let setup = setup(&scanned);
    let page = rules::project_configuration(report, setup, &setup.projects[0]);
    let settings = page.settings.expect("project settings");
    let sources = |key: &str| {
        settings
            .merged
            .iter()
            .find(|row| row.key == key)
            .expect("merged value")
            .value
            .as_ref()
            .unwrap()
            .entries
            .iter()
            .map(|entry| {
                let id = &entry.written.as_ref().expect("leaf source").file;
                let source = report.files.iter().find(|file| file.id == *id).unwrap();
                (entry.text.as_str(), source.path.as_str())
            })
            .collect::<Vec<_>>()
    };
    let local = "~/work/app/.claude/settings.local.json";
    assert_eq!(
        sources("availableModels"),
        [
            ("user", "~/.claude/settings.json"),
            ("shared", "~/.claude/settings.json"),
            ("project", "~/work/app/.claude/settings.json"),
            ("local", local),
        ]
    );
    assert_eq!(
        sources("fallbackModel"),
        [("second", local), ("first", local)]
    );
}

#[test]
fn inherited_trust_does_not_borrow_external_approval_and_an_invalid_field_is_not_false() {
    let fixture = Fixture::new();
    fixture.home("work/app/CLAUDE.md", "@../external.md\n");
    fixture.home("work/external.md", "@leaf.md\n");
    fixture.home("work/leaf.md", "external leaf\n");
    let parent = fixture.path("work");
    let child = fixture.path("work/app");
    for (field, expected) in [
        (None, Some(MemoryOff::ExternalApproval)),
        (Some(json!("false")), Some(MemoryOff::ExternalApproval)),
        (Some(json!(false)), Some(MemoryOff::ExternalApprovalFalse)),
        (Some(json!(true)), None),
    ] {
        let mut facts = json!({"lastSessionId": "fixture"});
        if let Some(record) = field {
            facts["hasClaudeMdExternalIncludesApproved"] = record;
        }
        let projects = json!({
            parent.to_str().unwrap(): {
                "hasTrustDialogAccepted": true,
                "hasClaudeMdExternalIncludesApproved": true
            },
            child.to_str().unwrap(): facts
        });
        fixture.home(".claude.json", &json!({"projects": projects}).to_string());
        let scanned = scan(&fixture.roots);
        let setup = setup(&scanned);
        let child = setup
            .projects
            .iter()
            .find(|row| row.path == "~/work/app")
            .expect("child project");
        assert_eq!(child.trust, Some(true));
        let page = rules::project_configuration(scanned.report(), setup, child);
        let instructions = page
            .kinds
            .iter()
            .find(|kind| kind.id == KindId::ClaudeMd)
            .expect("instructions");
        let order = rules::read_order(instructions);
        for name in ["external.md", "leaf.md"] {
            let item = instructions
                .items
                .iter()
                .find(|item| item.name == name)
                .unwrap();
            let Detail::Memory(memory) = &item.detail else {
                panic!("memory")
            };
            assert_eq!(memory.off, expected, "{name}");
            assert_eq!(order.idle.contains(&item.id), expected.is_some());
            assert_eq!(
                order.now.iter().any(|slot| slot.item == item.id),
                expected.is_none()
            );
            let file = page
                .files
                .iter()
                .find(|file| file.file == item.file)
                .unwrap();
            assert_eq!(file.idle, expected.is_some(), "{name}");
        }
    }
}
