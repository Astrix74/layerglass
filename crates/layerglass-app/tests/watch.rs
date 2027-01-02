//! Watches registered locations and rereads after disk changes. A report that differs from the last
//! one the UI fetched can trigger another notification until `update` retrieves it.

mod test_mac;

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use layerglass_app::{ChangeListener, Core};
use layerglass_core::model::ReportChange;
use test_mac::Mac;

/// The maximum wait for event coalescing, the minimum interval between reads, and system dispatch.
const PATIENCE: Duration = Duration::from_secs(10);

/// The time allowed for a requested read to finish, including event coalescing, the interval
/// between reads, and the scan itself.
const SETTLED: Duration = Duration::from_millis(650);

/// Sends the test a notification for each callback.
struct Notes(Mutex<Sender<()>>);

impl ChangeListener for Notes {
    fn changed(&self) {
        let _ = self.0.lock().expect("sender").send(());
    }
}

/// Creates a core for the simulated Mac, runs the initial scan, starts watching, and returns the
/// core and a receiver for callback notifications.
fn watching(mac: &Mac) -> (Arc<Core>, Receiver<()>) {
    let core = Arc::new(mac.core());
    core.scan().unwrap();
    let (send, notes) = channel();
    Arc::clone(&core).watch(Arc::new(Notes(Mutex::new(send))));
    (core, notes)
}

#[test]
fn a_required_hook_script_can_appear_disappear_and_appear_without_editing_settings() {
    use layerglass_core::model::{DiagnosticReason, DiagnosticState, KindId, ReferenceProblem};

    let mac = Mac::new();
    let root = mac.home("tools/fixture", "");
    let target = root.parent().unwrap().join("scripts/run.py");
    mac.home(".claude/settings.json", &serde_json::json!({
        "hooks": {"PreToolUse": [{"hooks": [{"type":"command","command":format!("python3 '{}'", target.display())}]}]}
    }).to_string());
    let (core, listener) = watching(&mac);
    let first = core.update(Vec::new()).unwrap().snapshot;
    let missing = |snapshot: &layerglass_app::Snapshot| {
        snapshot
            .setup_view(Vec::new())
            .scopes
            .into_iter()
            .flat_map(|scope| scope.diagnostics)
            .find(|issue| {
                issue.kind == KindId::Hooks
                    && issue.state == DiagnosticState::Problem
                    && issue.reason
                        == DiagnosticReason::Reference {
                            problem: ReferenceProblem::Missing,
                        }
            })
    };
    let initial = missing(&first)
        .expect("the missing path should be confirmed")
        .id;
    let added = mac.home("tools/scripts/run.py", "print('fixture')\n");
    listener.recv_timeout(PATIENCE).expect(
        "expected a notification when the intermediate directories and script were created",
    );
    assert!(missing(&core.update(Vec::new()).unwrap().snapshot).is_none());
    std::fs::remove_file(added).unwrap();
    listener
        .recv_timeout(PATIENCE)
        .expect("expected a notification when the script was deleted");
    assert_eq!(
        missing(&core.update(Vec::new()).unwrap().snapshot)
            .unwrap()
            .id,
        initial
    );
    mac.home("tools/scripts/run.py", "print('restored')\n");
    listener
        .recv_timeout(PATIENCE)
        .expect("expected a notification when the script was restored");
    assert!(missing(&core.update(Vec::new()).unwrap().snapshot).is_none());
}

/// Fetches the report as soon as a notification arrives. This keeps notifications queued before the
/// consumer thread runs from looking like new changes after the fetch.
struct TakingChanges {
    core: Weak<Core>,
    changes: Sender<ReportChange>,
}

impl ChangeListener for TakingChanges {
    fn changed(&self) {
        if let Some(core) = self.core.upgrade() {
            let _ = self
                .changes
                .send(core.update(Vec::new()).expect("updated").change);
        }
    }
}

#[test]
fn a_change_to_a_file_the_read_used_is_told_and_update_names_it() {
    let mac = Mac::new();
    let settings = mac.home(".claude/settings.json", r#"{ "model": "opus" }"#);
    let replacement = mac.home("next-settings", r#"{ "model": "sonnet" }"#);
    let core = Arc::new(mac.core());
    core.scan().unwrap();
    let (send, changes) = channel();
    Arc::clone(&core).watch(Arc::new(TakingChanges {
        core: Arc::downgrade(&core),
        changes: send,
    }));
    // A single replacement produces one new version. No read can see a truncated file before the
    // final value is written.
    std::fs::rename(replacement, settings).expect("changed");
    let change = changes.recv_timeout(PATIENCE).expect("told of the change");
    assert!(
        change
            .named
            .iter()
            .any(|file| file.path == "~/.claude/settings.json"),
        "{change:?}"
    );
    // Check behavior after actual delivery. Explicitly rereading the same content shouldn't trigger
    // another notification.
    core.look_again();
    assert!(matches!(
        changes.recv_timeout(SETTLED),
        Err(RecvTimeoutError::Timeout)
    ));
}

#[test]
fn a_report_swift_has_not_taken_yet_is_told_again_on_the_next_read() {
    let mac = Mac::new();
    let settings = mac.home(".claude/settings.json", r#"{ "model": "opus" }"#);
    let (core, notes) = watching(&mac);
    std::fs::write(&settings, r#"{ "model": "sonnet" }"#).expect("changed");
    notes.recv_timeout(PATIENCE).expect("told of the change");
    // Swift still shows the first report, so the next reread must notify the UI of the difference
    // again.
    core.look_again();
    notes.recv_timeout(PATIENCE).expect("told again");
    // After Swift fetches the latest report, rereading the same state needs no further
    // notification.
    core.update(Vec::new()).expect("updated");
    core.look_again();
    assert_eq!(notes.recv_timeout(SETTLED), Err(RecvTimeoutError::Timeout));
}

#[test]
fn looking_again_with_nothing_changed_tells_nothing() {
    let mac = Mac::new();
    mac.home(".claude/settings.json", r#"{ "model": "opus" }"#);
    let (core, notes) = watching(&mac);
    core.look_again();
    assert_eq!(notes.recv_timeout(SETTLED), Err(RecvTimeoutError::Timeout));
    let update = core.update(Vec::new()).expect("updated");
    assert!(update.change.named.is_empty() && update.change.flash.is_empty());
}

#[test]
fn moving_a_key_refreshes_its_position_and_breaking_or_mending_the_file_names_it() {
    let mac = Mac::new();
    let file = mac.home(".claude/settings.json", r#"{ "model": "opus" }"#);
    let (core, notes) = watching(&mac);
    let original = core.update(Vec::new()).expect("original").snapshot;
    let id = original.report().files[0].id.clone();
    let revision = original
        .read_file(id.clone(), None)
        .expect("original file")
        .revision;

    std::fs::write(&file, "{\n  \"model\": \"opus\"\n}").expect("moved key");
    core.look_again();
    notes.recv_timeout(PATIENCE).expect("position changed");
    let moved = core.update(Vec::new()).expect("new position");
    assert!(moved.change.flash.is_empty() && moved.change.named.is_empty());
    assert_ne!(moved.snapshot.report().files[0].revision, revision);
    assert_eq!(original.report().files[0].revision, revision);
    assert!(matches!(
        original.read_file(id.clone(), None),
        Err(layerglass_app::LayerglassError::FileChanged { .. })
    ));
    assert_eq!(
        moved.snapshot.read_file(id, None).unwrap().revision,
        moved.snapshot.report().files[0].revision
    );

    for (text, broken) in [("{", true), ("{}", false)] {
        std::fs::write(&file, text).expect("changed file");
        core.look_again();
        notes.recv_timeout(PATIENCE).expect("format changed");
        let changed = core.update(Vec::new()).expect("format update").change;
        assert!(
            changed.named.iter().any(
                |meta| meta.path == "~/.claude/settings.json" && meta.error.is_some() == broken
            )
        );
    }
}

/// Measures OS notification, event coalescing, snapshot publication, and consumption. Window
/// rendering is checked separately.
#[cfg(unix)]
#[test]
#[ignore = "run separately to measure file event latency in a release build"]
fn release_edit_to_snapshot() {
    use std::time::Instant;

    const SAMPLES: usize = 30;
    for count in [250, 750] {
        let mac = Mac::new();
        for index in 0..count {
            let name = format!("demo-{index}");
            let file = mac.home(
                &format!(".agents/skills/{name}/SKILL.md"),
                &format!("---\nname: {name}\ndescription: Fixture\n---\n# Demo"),
            );
            let dest = mac.path(&format!(".claude/skills/{name}"));
            std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
            std::os::unix::fs::symlink(file.parent().unwrap(), dest).unwrap();
        }
        let file = mac.home(".claude/CLAUDE.md", "# Initial\n");
        let (core, notes) = watching(&mac);
        let mut samples = Vec::new();
        for index in 0..=SAMPLES {
            let heading = format!("# Round {index:02}\n");
            let start = Instant::now();
            std::fs::write(&file, &heading).unwrap();
            loop {
                notes
                    .recv_timeout(PATIENCE.saturating_sub(start.elapsed()))
                    .expect("file notification");
                let snapshot = core.update(Vec::new()).unwrap().snapshot;
                let report = snapshot.window_report().unwrap();
                assert!(report.files.len() >= count);
                if report.tools[0].setups[0].kinds.iter().flat_map(|k| &k.items).any(|i| {
                    matches!(&i.detail, layerglass_core::model::Detail::Memory(m) if m.hint.as_deref()==Some(heading[2..].trim()))
                }) {
                    break;
                }
            }
            if index > 0 {
                samples.push(start.elapsed());
            }
        }
        samples.sort_unstable();
        let p95 = samples[(SAMPLES * 95).div_ceil(100) - 1];
        eprintln!(
            "{count} shared skills, {SAMPLES} edits: p50 {:?}, p95 {p95:?}",
            samples[SAMPLES.div_ceil(2) - 1]
        );
        assert!(p95 <= Duration::from_millis(500));
    }
}

#[cfg(unix)]
#[test]
fn retargeting_an_import_folder_updates_the_live_snapshot_and_watches_the_new_target() {
    use std::os::unix::fs::symlink;
    let mac = Mac::new();
    mac.home(".claude/CLAUDE.md", "@~/aliases/current/rule.md\n");
    mac.home("first/rule.md", "# First\n");
    mac.home("second/rule.md", "# Second\n");
    std::fs::create_dir_all(mac.path("aliases")).unwrap();
    let entry = mac.path("aliases/current");
    symlink(mac.path("first"), &entry).unwrap();
    let (core, notes) = watching(&mac);
    let current = || core.update(Vec::new()).unwrap().snapshot;
    let contents = |snapshot: Arc<layerglass_app::Snapshot>| {
        let file = snapshot
            .report()
            .files
            .into_iter()
            .find(|f| f.name == "rule.md")
            .unwrap();
        snapshot.read_file(file.id, None).unwrap().text
    };
    assert_eq!(contents(current()), "# First");
    assert_eq!(notes.recv_timeout(SETTLED), Err(RecvTimeoutError::Timeout));
    symlink(mac.path("second"), mac.path("aliases/next")).unwrap();
    std::fs::rename(mac.path("aliases/next"), &entry).unwrap();
    notes
        .recv_timeout(PATIENCE)
        .expect("expected a notification when the directory symlink changed targets");
    assert_eq!(contents(current()), "# Second");
    assert_eq!(notes.recv_timeout(SETTLED), Err(RecvTimeoutError::Timeout));
    mac.home("second/rule.md", "# Updated in place\n");
    notes
        .recv_timeout(PATIENCE)
        .expect("changes to the new target should trigger a reread");
    assert_eq!(contents(current()), "# Updated in place");
}

#[test]
fn stopping_inside_progress_blocks_publication_and_late_registration_without_deadlock() {
    struct Stop(Arc<Core>);
    impl layerglass_app::ScanProgress for Stop {
        fn found_tools(&self, _: Vec<layerglass_core::model::ToolHeading>) {
            self.0.finish_watching();
        }
    }
    let mac = Mac::new();
    mac.home(".claude/settings.json", "{}");
    let core = Arc::new(mac.core());
    assert!(core.scan_reporting(Arc::new(Stop(core.clone()))).is_err());
    let (send, receive) = std::sync::mpsc::channel();
    core.clone().watch(Arc::new(Notes(Mutex::new(send))));
    core.look_again();
    assert!(core.update(vec![]).is_err());
    assert!(matches!(
        receive.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Disconnected)
    ));
}

#[test]
fn rechecking_detects_a_tool_directory_without_other_configuration_changes() {
    let mac = Mac::new();
    let (core, listener) = watching(&mac);
    let found = || {
        core.update(vec![])
            .unwrap()
            .snapshot
            .setup_view(vec![])
            .installations
            .iter()
            .any(|item| item.name == "OpenCode" && item.has_configuration)
    };
    assert!(!found());
    mac.home(".config/opencode/opencode.json", "{}");
    core.look_again();
    listener.recv_timeout(PATIENCE).expect("new directory");
    assert!(found());
    std::fs::remove_file(mac.path(".config/opencode/opencode.json")).unwrap();
    std::fs::remove_dir(mac.path(".config/opencode")).unwrap();
    core.look_again();
    let deadline = std::time::Instant::now() + PATIENCE;
    loop {
        listener
            .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
            .expect("removed directory");
        if !found() {
            break;
        }
    }
}

#[test]
fn looking_again_refreshes_database_projects_without_a_configuration_edit() {
    let mac = Mac::new();
    mac.home("workspace/README", "");
    let db = rusqlite::Connection::open(mac.home(".zcode/cli/db/db.sqlite", "")).unwrap();
    db.execute_batch("CREATE TABLE session(id, directory, task_type, time_updated, time_archived, time_deleted);").unwrap();
    let (core, listener) = watching(&mac);
    // Attaching the watcher for the first time triggers a reread. Wait for it to finish before
    // changing the database.
    assert_eq!(
        listener.recv_timeout(SETTLED),
        Err(RecvTimeoutError::Timeout)
    );
    db.execute(
        "INSERT INTO session VALUES('a',?1,'interactive',5100,NULL,NULL)",
        [mac.path("workspace").to_str()],
    )
    .unwrap();
    assert_eq!(
        listener.recv_timeout(SETTLED),
        Err(RecvTimeoutError::Timeout)
    );
    core.look_again();
    listener.recv_timeout(PATIENCE).expect("new project");
    let rows = core.update(vec![]).unwrap().snapshot.project_rows(vec![]);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].last_used, Some(5));
}

#[test]
fn changing_only_kimi_project_records_refreshes_the_project_and_its_skills() {
    let mac = Mac::new();
    mac.home("repo/file", "");
    mac.home(
        "shared/.kimi-code/skills/demo.md",
        "---\nname: demo\ndescription: Example\n---\nbody",
    );
    let registry = mac.home(".kimi-code/projects.json", "{}");
    let (core, notes) = watching(&mac);
    let rows = |core: &Core| {
        let report = core.update(Vec::new()).unwrap().snapshot.report();
        layerglass_core::rules::project_rows(&report, &[])
    };
    assert!(rows(&core).is_empty());
    let records = serde_json::json!({
        "schema_version": 1,
        "projects": {"one": {
            "name": "repo", "kind": "implicit", "root": mac.path("repo"),
            "additional_dirs": [mac.path("shared")],
            "created_at": "2025-01-01T00:00:00Z", "last_opened_at": "2025-01-01T00:00:00Z"
        }},
        "deleted_project_ids": []
    });
    std::fs::write(&registry, records.to_string()).unwrap();
    notes
        .recv_timeout(PATIENCE)
        .expect("expected a notification when the project list was updated");
    let report = core.update(Vec::new()).unwrap().snapshot.report();
    assert_eq!(layerglass_core::rules::project_rows(&report, &[]).len(), 1);
    assert!(
        report
            .files
            .iter()
            .any(|f| f.path.ends_with("skills/demo.md"))
    );
    std::fs::write(&registry, "{}").unwrap();
    notes
        .recv_timeout(PATIENCE)
        .expect("expected a notification when the project list was cleared");
    assert!(rows(&core).is_empty());
}

#[test]
fn a_changed_resource_root_notifies_and_preserves_the_selected_member() {
    use layerglass_core::model::Detail;
    let mac = Mac::new();
    let root = ".openclaw/skills/demo";
    mac.home(
        &format!("{root}/SKILL.md"),
        "---\nname: demo\ndescription: example\n---\n",
    );
    mac.home(&format!("{root}/keep.txt"), "keep");
    let (core, notes) = watching(&mac);
    let old = core.update(vec![]).unwrap().snapshot;
    let id = old
        .report()
        .tools
        .iter()
        .flat_map(|t| &t.setups)
        .flat_map(|s| &s.kinds)
        .flat_map(|k| &k.items)
        .find_map(|i| match &i.detail {
            Detail::Declaration(d) => d.contents.as_ref().map(|f| f.id.clone()),
            _ => None,
        })
        .unwrap();
    let row = old
        .directory_page(id.clone(), 0)
        .unwrap()
        .rows
        .into_iter()
        .find(|r| r.name == "keep.txt")
        .unwrap();
    let selected = old.resource_file(id.clone(), row.id).unwrap();
    assert_eq!(
        old.resource_page(Arc::clone(&selected), 0, false)
            .unwrap()
            .text,
        "keep"
    );
    core.look_again();
    assert_eq!(notes.recv_timeout(SETTLED), Err(RecvTimeoutError::Timeout));
    mac.home(&format!("{root}/new.txt"), "new");
    core.look_again();
    notes.recv_timeout(PATIENCE).unwrap();
    let fresh = core.update(vec![]).unwrap().snapshot;
    assert!(old.directory_page(id, 0).is_err());
    assert_eq!(
        fresh.resource_page(selected, 0, false).unwrap().text,
        "keep"
    );
    core.finish_watching();
}
