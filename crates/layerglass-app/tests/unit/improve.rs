#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::request::session_error;
use super::*;
use crate::LayerglassError;
use layerglass_review::model::ReviewWindow;
use std::fs;
use std::os::unix::fs::PermissionsExt;

struct LocalVolumes;

impl crate::MountedVolumes for LocalVolumes {
    fn volumes(&self) -> Option<Vec<layerglass_core::MountedVolume>> {
        Some(vec![layerglass_core::MountedVolume {
            path: b"/".to_vec(),
            flags: layerglass_core::LOCAL_VOLUME_FLAG,
        }])
    }
}

#[test]
fn planned_review_uses_the_saved_desktop_client_then_the_same_accounts_cli() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let home = root.join("home");
    let system = root.join("system");
    let settings = home.join(".codex");
    let sessions = settings.join("sessions/2026/12/01");
    let contents = system.join("Applications/ChatGPT.app/Contents");
    let bundled = contents.join("Resources/codex-cli/bin/codex");
    let cli = home.join(".local/bin/codex");
    for program in [&cli, &bundled, &contents.join("MacOS/ChatGPT")] {
        fs::create_dir_all(program.parent().unwrap()).unwrap();
        fs::write(program, "").unwrap();
        fs::set_permissions(program, fs::Permissions::from_mode(0o700)).unwrap();
    }
    fs::write(
        contents.join("Info.plist"),
        r#"<?xml version="1.0"?><plist version="1.0"><dict>
        <key>CFBundleIdentifier</key><string>com.openai.codex</string>
        <key>CFBundleExecutable</key><string>ChatGPT</string>
        </dict></plist>"#,
    )
    .unwrap();
    fs::create_dir_all(&sessions).unwrap();
    fs::write(settings.join("config.toml"), "model='demo'").unwrap();
    fs::write(settings.join("AGENTS.md"), "project policy").unwrap();
    let meta = serde_json::json!({"type":"session_meta","payload":{"id":"saved","cwd":home,"thread_source":"user"}});
    let user = serde_json::json!({"type":"event_msg","ordinal":1,"timestamp":"2026-12-01T09:00:00Z",
        "payload":{"type":"item_completed","turn_id":"t","item":{"type":"UserMessage",
        "id":"u","content":[{"type":"text","text":"check the rules"}]}}});
    fs::write(
        sessions.join("rollout-saved.jsonl"),
        format!("{meta}\n{user}\n"),
    )
    .unwrap();
    let roots = layerglass_core::Roots {
        home,
        system,
        user_name: None,
        added: vec![],
    };
    let core = Core::with_roots(roots, root.join("data"), Arc::new(LocalVolumes));
    let snapshot = core.scan().unwrap();
    let tool = ToolId::Codex;
    let place = ReviewPlace {
        tool,
        setup: snapshot
            .report()
            .tools
            .iter()
            .find(|t| t.id == tool)
            .unwrap()
            .setups[0]
            .id
            .clone(),
        project: None,
    };
    let clients = &snapshot
        .scan
        .installations()
        .iter()
        .find(|i| i.name == "Codex")
        .unwrap()
        .clients;
    assert!(!clients[0].desktop);
    let saved = clients.iter().find(|c| c.desktop).unwrap().id.clone();
    let improve = core.improve().unwrap();
    improve
        .set_schedule(
            place,
            Some(Schedule {
                hour: 8,
                weekday: None,
            }),
            Some(saved.clone()),
        )
        .unwrap();
    drop(improve);
    let improve = core.improve().unwrap();
    let plan = improve.planned().remove(0);
    let window = core.another_window([(tool, plan.client.unwrap())].into());
    let snapshot = window.scan().unwrap();
    let period = Some(ReviewWindow {
        after: 0,
        through: i64::MAX,
    });
    for program in [bundled, cli] {
        let request = improve.reread(&snapshot, &plan.place, &[], period).unwrap();
        assert!(request.automatic);
        assert_eq!(request.agent.program, program);
        assert_eq!(request.agent.home, settings);
        assert!(
            request
                .known
                .rules
                .iter()
                .any(|r| r.text == "project policy")
        );
        assert_eq!(improve.planned()[0].client.as_ref(), Some(&saved));
        fs::remove_file(program).unwrap();
    }
    assert!(matches!(
        improve.reread(&snapshot, &plan.place, &[], period),
        Err(ReviewError::NoProgram)
    ));
}

#[test]
fn registered_dialogue_keeps_its_permission_after_window_close_but_not_revocation() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let roots = layerglass_core::Roots {
        home: root.join("home"),
        system: root.join("system"),
        user_name: None,
        added: vec![],
    };
    fs::create_dir_all(&roots.home).unwrap();
    let core = Core::with_roots(roots, root.join("data"), Arc::new(LocalVolumes));
    let snapshot = core.scan().unwrap();
    assert!(snapshot.active());
    core.retire();
    assert!(!snapshot.active());
    assert!(dialogue::authorized(&snapshot));
    core.window.revoke_snapshots();
    assert!(!dialogue::authorized(&snapshot));
}

#[test]
fn review_copy_failures_preserve_the_reason_but_mask_the_detail() {
    let error = session_error(LayerglassError::SessionCopyFailed {
        detail: "could not copy API_KEY=synthetic_secret".into(),
    });
    let ReviewError::Session(SessionProblem::CopyFailed { detail }) = error else {
        panic!("{error:?}")
    };
    assert!(detail.starts_with("could not copy"));
    assert!(!detail.contains("synthetic_secret"));
}
