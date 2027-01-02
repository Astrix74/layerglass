use super::*;

#[test]
fn nothing_answers_before_the_first_read() {
    let mac = Mac::new();
    let core = mac.core();
    assert!(matches!(
        core.update(Vec::new()),
        Err(LayerglassError::NotScanned)
    ));
}

#[test]
fn startup_reports_real_installations_before_reading_their_configuration() {
    use layerglass_app::ScanProgress;
    use layerglass_core::model::ToolHeading;
    use std::sync::{Arc, Mutex};

    struct Progress {
        fixture: Mac,
        received: Mutex<Vec<ToolHeading>>,
    }
    impl ScanProgress for Progress {
        fn found_tools(&self, tools: Vec<ToolHeading>) {
            *self.received.lock().unwrap() = tools;
            self.fixture.home(
                ".claude/CLAUDE.md",
                "# Created after the discovery notification\n",
            );
        }
    }
    let mac = Mac::new();
    mac.home(".claude/settings.json", "{}");
    let protected = format!("sk-{}", "a".repeat(31));
    for (package, version) in [
        ("@anthropic-ai/claude-code", "2.1.334"),
        ("@openai/codex", "0.172.0"),
    ] {
        mac.home(
            &format!(".npm-global/lib/node_modules/{package}/package.json"),
            &serde_json::json!({"version": format!("{version}+{protected}")}).to_string(),
        );
    }
    let core = mac.core();
    let progress = Arc::new(Progress {
        fixture: mac,
        received: Mutex::default(),
    });
    let result = core.scan_reporting(progress.clone()).unwrap().report();
    let headings = progress.received.lock().unwrap();
    let supported = layerglass_app::supported_tools();
    assert_eq!(
        supported,
        headings
            .iter()
            .map(|heading| heading.id)
            .collect::<Vec<_>>()
    );
    assert_eq!(
        supported
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        supported.len()
    );
    assert_eq!(headings.len(), result.tools.len());
    for (heading, tool) in headings.iter().zip(result.tools) {
        if !matches!(
            heading.id,
            layerglass_core::model::ToolId::ClaudeCode | layerglass_core::model::ToolId::Codex
        ) {
            assert_eq!(heading.status, layerglass_core::model::ToolStatus::NotFound);
            assert_eq!(heading.status, tool.status);
            assert!(heading.version.is_none() && tool.setups.is_empty());
            continue;
        }
        assert_eq!(
            heading.status,
            layerglass_core::model::ToolStatus::Installed
        );
        assert!(heading.version.as_deref().unwrap().ends_with("+••••••••"));
        assert_eq!(
            (heading.id, &heading.version, &heading.status),
            (tool.id, &tool.version, &tool.status)
        );
    }
    assert!(
        result
            .files
            .iter()
            .any(|file| file.path == "~/.claude/CLAUDE.md")
    );
}

#[test]
fn the_last_read_answers_until_the_next_one() {
    let mac = Mac::new();
    mac.home(".claude/CLAUDE.md", "# Me\n\nAlways use rust here.\n");
    let core = mac.core();
    let snapshot = core.scan().unwrap();
    let report = snapshot.report();
    let id = file_id(&report, "~/.claude/CLAUDE.md");
    let view = snapshot.read_file(id.clone(), None).expect("opened");
    assert!(view.text.contains("Always use rust here."));
    // Files added after the scan appear only in the next snapshot.
    mac.home(
        ".claude/agents/rev.md",
        "---\nname: rev\ndescription: Reviews\n---\n",
    );
    let files = |report: &Report| report.files.len();
    assert_eq!(
        files(&core.update(Vec::new()).expect("kept").snapshot.report()),
        files(&report)
    );
    assert!(files(&core.scan().unwrap().report()) > files(&report));
    assert!(matches!(
        snapshot.read_file("nope".to_owned(), None),
        Err(LayerglassError::UnknownFile { file }) if file == "nope"
    ));
}

#[test]
#[cfg(unix)]
fn standalone_codex_is_visible_without_inventing_a_version() {
    use std::os::unix::fs::PermissionsExt;
    let mac = Mac::new();
    mac.home(".local/bin/codex", "fixture");
    std::fs::set_permissions(
        mac.path(".local/bin/codex"),
        std::fs::Permissions::from_mode(0o700),
    )
    .unwrap();
    let report = mac.core().scan().unwrap().report();
    let tool = report
        .tools
        .iter()
        .find(|t| t.id == layerglass_core::model::ToolId::Codex)
        .unwrap();
    assert_eq!(tool.status, layerglass_core::model::ToolStatus::Installed);
    assert!(tool.version.is_none());
}
