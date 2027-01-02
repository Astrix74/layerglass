//! Tests listing sessions from a snapshot and reading them incrementally. Checks that the session
//! API stops returning content after cancellation or loss of authorization.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

mod test_mac;

use std::sync::Arc;

use layerglass_app::{
    FoundSessions, LayerglassError, OpenSession, SessionReading, Snapshot, reads_sessions,
    supported_tools, tool_name,
};
use layerglass_core::model::{SessionMatch, Speaker, StepFilter};
use layerglass_core::project_id;
use test_mac::Mac;

const SESSION: &str = ".claude/projects/shop/11111111-0000.jsonl";

fn mac() -> Mac {
    let mac = Mac::new();
    mac.home(".claude/settings.json", "{}");
    mac.home("shop/README.md", "");
    let cwd = mac.path("shop").display().to_string();
    let row = |kind: &str, seconds: u32, content: serde_json::Value| {
        serde_json::json!({
            "type": kind, "cwd": cwd, "timestamp": format!("2026-12-01T08:00:{seconds:02}Z"),
            "message": {"role": kind, "content": content},
        })
        .to_string()
    };
    let lines = [
        row("user", 0, "修一下价格".into()),
        row(
            "assistant",
            1,
            serde_json::json!([{"type": "tool_use", "id": "a", "name": "Bash", "input": {"command": "pnpm test"}}]),
        ),
        row(
            "user",
            2,
            serde_json::json!([{"type": "tool_result", "tool_use_id": "a", "content": "ok"}]),
        ),
    ];
    mac.home(SESSION, &(lines.join("\n") + "\n"));
    mac
}

fn setup(snapshot: &Snapshot) -> String {
    snapshot.report().tools[0].setups[0].id.clone()
}

fn found(mac: &Mac, snapshot: &Snapshot) -> Arc<FoundSessions> {
    let project = project_id(&mac.path("shop"));
    snapshot
        .sessions(setup(snapshot), Some(project), SessionReading::new())
        .unwrap()
}

fn search(session: &OpenSession, query: &str) -> Vec<SessionMatch> {
    session.search(query.into(), StepFilter::All, SessionReading::new())
}

fn opened(found: &FoundSessions) -> Arc<OpenSession> {
    found.open(found.rows()[0].id.clone()).unwrap()
}

#[test]
fn a_session_is_counted_only_when_opened_and_can_be_expanded() {
    let mac = mac();
    let core = mac.core();
    let snapshot = core.scan().unwrap();
    let found = found(&mac, &snapshot);
    let rows = found.rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].title.as_str(), rows[0].counts),
        ("修一下价格", None)
    );
    let session = opened(&found);
    let update = session.read(SessionReading::new()).unwrap().unwrap();
    let detail = update.detail;
    assert_eq!(detail.summary.id, rows[0].id);
    let counts = detail.summary.counts.unwrap();
    assert_eq!((counts.messages, counts.operations), (1, 1));
    assert_eq!(detail.turns[0].speaker, Speaker::User);
    assert_eq!(
        session
            .words(0, Some(update.message_versions[&0]))
            .unwrap()
            .unwrap()
            .text,
        "修一下价格"
    );
    let steps = session.steps(0, StepFilter::Commands, 0, 10);
    assert_eq!(steps[0].title, "pnpm test");
    assert_eq!(
        session
            .parts(steps[0].clone(), false)
            .unwrap()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn an_open_session_survives_a_refresh_but_not_the_end_of_its_window() {
    let mac = mac();
    let core = mac.core();
    let snapshot = core.scan().unwrap();
    let session = opened(&found(&mac, &snapshot));
    drop(snapshot);
    core.scan().unwrap();
    assert!(session.read(SessionReading::new()).unwrap().is_some());
    let matches = search(&session, "PNPM");
    assert_eq!(matches[0].steps, session.steps(0, StepFilter::All, 0, 1));
    assert!(search(&session, "价格")[0].words);
    let edits = session.search("pnpm".into(), StepFilter::Edits, SessionReading::new());
    assert!(edits.is_empty());
    let stop = SessionReading::new();
    stop.cancel();
    assert!(
        session
            .search("pnpm".into(), StepFilter::All, stop)
            .is_empty()
    );

    core.retire();
    assert!(matches!(
        session.read(SessionReading::new()),
        Err(LayerglassError::NotScanned)
    ));
    assert!(session.steps(0, StepFilter::All, 0, 10).is_empty());
    assert!(session.words(0, None).is_err());
    assert!(search(&session, "价格").is_empty());
}

#[test]
fn a_list_outlives_a_config_change_but_not_a_removed_folder() {
    let mac = mac();
    mac.home("work/claude/settings.json", "{}");
    let core = mac.core();
    core.scan().unwrap();
    let folder = mac.path("work/claude").display().to_string();
    let snapshot = core.add_folder(folder).unwrap().snapshot;
    let before = found(&mac, &snapshot);
    mac.home(".claude/settings.json", r#"{"model": "opus"}"#);
    core.scan().unwrap();
    assert!(before.usable());
    assert!(
        opened(&before)
            .read(SessionReading::new())
            .unwrap()
            .is_some()
    );

    let added = snapshot.report().registered_folders[0].id.clone();
    let snapshot = core.remove_folder(added).unwrap();
    assert!(!before.usable());
    let id = before.rows()[0].id.clone();
    assert!(opened(&before).read(SessionReading::new()).is_err());
    let after = found(&mac, &snapshot);
    assert!(after.usable());
    assert_eq!(after.rows()[0].id, id);
}

#[test]
fn a_cancelled_reading_stops_and_the_next_one_continues() {
    let mac = mac();
    let core = mac.core();
    let session = opened(&found(&mac, &core.scan().unwrap()));
    let reading = SessionReading::new();
    reading.cancel();
    assert!(session.read(reading).unwrap().is_none());
    let detail = session.read(SessionReading::new()).unwrap().unwrap().detail;
    assert_eq!(detail.turns.len(), 1);
    assert_eq!(detail.summary.counts.unwrap().operations, 1);
}

#[test]
fn tools_whose_sessions_can_be_read_are_known_before_listing() {
    let readable: Vec<_> = supported_tools()
        .into_iter()
        .filter(|tool| reads_sessions(*tool))
        .map(tool_name)
        .collect();
    assert_eq!(
        readable,
        [
            "Claude Code",
            "Codex",
            "OpenCode",
            "ZCode",
            "Kimi Code",
            "OpenClaw",
            "Antigravity CLI"
        ]
    );
}

#[test]
fn an_unknown_setup_or_session_is_refused() {
    let mac = mac();
    let core = mac.core();
    let snapshot = core.scan().unwrap();
    assert!(
        snapshot
            .sessions("nothing".to_owned(), None, SessionReading::new())
            .is_err()
    );
    assert!(found(&mac, &snapshot).open("nothing".to_owned()).is_none());
}

fn rollout(mac: &Mac, id: &str, project: &str, message: &str) -> String {
    let meta = serde_json::json!({"type":"session_meta","payload":{"id":id,"cwd":mac.path(project),"thread_source":"user"}});
    let user = serde_json::json!({"type":"event_msg","ordinal":1,
        "payload":{"type":"item_completed","turn_id":"t","item":{"type":"UserMessage",
        "id":"u","content":[{"type":"text","text":message}]}}});
    format!("{meta}\n{user}\n")
}

#[test]
fn a_list_rejects_a_different_session_or_project_on_first_read_and_refresh() {
    let mac = Mac::new();
    mac.home(".codex/config.toml", "model = 'test'");
    mac.home("shop/README.md", "shop");
    mac.home("other/README.md", "other");
    let log = ".codex/sessions/2026/12/01/rollout-original.jsonl";
    mac.home(log, &rollout(&mac, "original", "shop", "First message"));
    let core = mac.core();
    let snapshot = core.scan().unwrap();
    let report = snapshot.report();
    let tool = report
        .tools
        .iter()
        .find(|t| t.id == layerglass_core::model::ToolId::Codex)
        .unwrap();
    let list = snapshot
        .sessions(
            tool.setups[0].id.clone(),
            Some(project_id(&mac.path("shop"))),
            SessionReading::new(),
        )
        .unwrap();
    let session = opened(&list);
    assert_eq!(
        session
            .read(SessionReading::new())
            .unwrap()
            .unwrap()
            .detail
            .turns[0]
            .text,
        "First message"
    );
    for (id, project) in [
        ("second", "shop"),
        ("original", "other"),
        ("second", "other"),
    ] {
        let next = mac.home("next.jsonl", &rollout(&mac, id, project, "Another project"));
        std::fs::rename(next, mac.path(log)).unwrap();
        for read in [opened(&list), session.clone()] {
            assert!(matches!(
                read.read(SessionReading::new()),
                Err(LayerglassError::SessionGone)
            ));
            assert!(read.words(0, None).is_err());
            assert!(search(&read, "Another project").is_empty());
        }
    }
    let next = mac.home(
        "next.jsonl",
        &rollout(&mac, "original", "shop", "Replacement text"),
    );
    std::fs::rename(next, mac.path(log)).unwrap();
    let stop = SessionReading::new();
    stop.cancel();
    assert!(session.read(stop).unwrap().is_none());
    let detail = session.read(SessionReading::new()).unwrap().unwrap().detail;
    assert_eq!(detail.turns[0].text, "Replacement text");
    std::fs::remove_file(mac.path(log)).unwrap();
    for read in [opened(&list), session.clone()] {
        assert!(matches!(
            read.read(SessionReading::new()),
            Err(LayerglassError::SessionGone)
        ));
        assert!(search(&read, "Replacement text").is_empty());
    }
    core.retire();
    assert!(session.read(SessionReading::new()).is_err());
}

#[test]
fn copying_an_old_step_rejects_a_replacement_with_the_same_number_and_parts() {
    let mac = mac();
    let core = mac.core();
    let snapshot = core.scan().unwrap();
    let session = opened(&found(&mac, &snapshot));
    session.read(SessionReading::new()).unwrap().unwrap();
    let old = session.steps(0, StepFilter::All, 0, 1).remove(0);
    let path = mac.path(SESSION);
    let content = std::fs::read_to_string(&path).unwrap();
    mac.home("replacement", &content.replace("pnpm test", "pnpm lint"));
    std::fs::rename(mac.path("replacement"), &path).unwrap();
    session.read(SessionReading::new()).unwrap().unwrap();
    let new = session.steps(0, StepFilter::All, 0, 1).remove(0);
    assert_eq!(new.number, old.number);
    assert_ne!(new.revision, old.revision);
    assert_eq!(session.parts(new, true).unwrap().unwrap().len(), 2);
    assert!(session.parts(old, true).unwrap().is_none());
}

#[test]
fn copying_a_message_rejects_an_edit_beyond_the_visible_prefix() {
    let mac = mac();
    let path = mac.path(SESSION);
    let message = serde_json::json!({"type":"user","cwd":mac.path("shop"),
        "timestamp":"2026-12-01T08:01:00Z","message":{"role":"user","content":"x".repeat(4096) + "old tail"}});
    let content = std::fs::read_to_string(&path).unwrap() + &message.to_string() + "\n";
    mac.home(SESSION, &content);
    let core = mac.core();
    let snapshot = core.scan().unwrap();
    let session = opened(&found(&mac, &snapshot));
    let old = session.read(SessionReading::new()).unwrap().unwrap();
    assert!(old.detail.turns[1].shortened);
    mac.home("edited", &content.replace("old tail", "new tail"));
    std::fs::rename(mac.path("edited"), &path).unwrap();
    let new = session.read(SessionReading::new()).unwrap().unwrap();
    assert_eq!(old.detail.turns[1].text, new.detail.turns[1].text);
    assert!(
        session
            .words(1, Some(old.message_versions[&1]))
            .unwrap()
            .is_none()
    );
}

#[test]
fn unrelated_output_does_not_invalidate_a_copy_in_progress() {
    use std::io::Write;
    let mac = mac();
    let core = mac.core();
    let snapshot = core.scan().unwrap();
    let session = opened(&found(&mac, &snapshot));
    let update = session.read(SessionReading::new()).unwrap().unwrap();
    let old = session.steps(0, StepFilter::All, 0, 1).remove(0);
    let reply = serde_json::json!({"type":"assistant","cwd":mac.path("shop"),"timestamp":"2026-12-01T08:00:03Z",
        "message":{"role":"assistant","content":[{"type":"text","text":"extra output"}]}});
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(mac.path(SESSION))
        .unwrap();
    writeln!(file, "{reply}").unwrap();
    session.read(SessionReading::new()).unwrap().unwrap();
    assert!(session.steps(0, StepFilter::All, 0, 10).len() > 1);
    assert_eq!(
        session.parts(old, true).unwrap().unwrap()[0].text,
        "pnpm test"
    );
    assert_eq!(
        session
            .words(0, Some(update.message_versions[&0]))
            .unwrap()
            .unwrap()
            .text,
        "修一下价格"
    );
}
