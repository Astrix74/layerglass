//! Tests multiple windows in one app. Windows with the same read options share a scan and a set of
//! watches. Switching clients, previewing a project, and closing a window affect only that window.

mod test_mac;

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use layerglass_app::{ChangeListener, Core, ScanProgress, Snapshot, WatchStart};
use layerglass_core::model::{ToolHeading, ToolId};
use layerglass_core::{PreferenceKey, PreferenceValue, Preferences};
use test_mac::{LocalVolumes, Mac};

/// The maximum wait for event coalescing, the minimum interval between reads, and system dispatch.
const PATIENCE: Duration = Duration::from_secs(10);

/// The time allowed for a pending read to finish before checking that no further notifications
/// arrive.
const SETTLED: Duration = Duration::from_millis(650);

/// Counts full scans by tracking reads of the `CodexConfig` preference, once per scan.
#[derive(Default)]
struct Scans(AtomicUsize);

impl Preferences for Scans {
    fn read(&self, key: PreferenceKey) -> Option<PreferenceValue> {
        if key == PreferenceKey::CodexConfig {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
        None
    }
}

/// Runs a scheduled action once when a scan reads system preferences.
#[derive(Default)]
struct During(Mutex<Option<Box<dyn FnOnce() + Send>>>);

impl Preferences for During {
    fn read(&self, _: PreferenceKey) -> Option<PreferenceValue> {
        let work = self.0.lock().expect("work").take();
        if let Some(work) = work {
            work();
        }
        None
    }
}

/// Records whether the initial scan reported progress.
#[derive(Default)]
struct Progress(AtomicUsize);

impl ScanProgress for Progress {
    fn found_tools(&self, _: Vec<ToolHeading>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

/// Forwards notifications to the test.
struct Notes(Mutex<Sender<()>>);

impl ChangeListener for Notes {
    fn changed(&self) {
        let _ = self.0.lock().expect("sender").send(());
    }
}

/// Requests the first report as a real window would. Returns the snapshot and whether the scan
/// reported progress.
fn open(core: &Core) -> (Arc<Snapshot>, bool) {
    let progress = Arc::new(Progress::default());
    let snapshot = core.scan_reporting(progress.clone()).expect("first report");
    (snapshot, progress.0.load(Ordering::SeqCst) > 0)
}

/// Starts watching files and returns the outcome and a receiver for this window's notifications.
fn watch(core: &Core) -> (WatchStart, Receiver<()>) {
    let (send, notes) = channel();
    let start = core.watch(Arc::new(Notes(Mutex::new(send))));
    (start, notes)
}

/// Checks whether the report includes this file.
fn has(snapshot: &Snapshot, path: &str) -> bool {
    snapshot.report().files.iter().any(|file| file.path == path)
}

/// Waits for this file to appear in the window's report.
fn wait_for(core: &Core, notes: &Receiver<()>, path: &str) -> Arc<Snapshot> {
    loop {
        notes
            .recv_timeout(PATIENCE)
            .expect("the window should receive a change notification");
        let snapshot = core.update(Vec::new()).expect("update").snapshot;
        if has(&snapshot, path) {
            return snapshot;
        }
    }
}

/// Sets up both the OpenCode desktop app and the standalone CLI. Only the standalone CLI uses
/// tui.json.
fn with_open_code_clients() -> Mac {
    let mac = Mac::new();
    mac.home(
        "Applications/OpenCode.app/Contents/Info.plist",
        r#"<plist version="1.0"><dict><key>CFBundleExecutable</key><string>OpenCode</string><key>CFBundleShortVersionString</key><string>1.2.3</string></dict></plist>"#,
    );
    mac.home(
        "Applications/OpenCode.app/Contents/MacOS/OpenCode",
        "fixture",
    );
    mac.home(
        ".npm-global/lib/node_modules/@opencode/cli/package.json",
        r#"{"name":"@opencode/cli","version":"2.1.0"}"#,
    );
    mac.home(".config/opencode/tui.json", "{}");
    mac.home(".config/opencode/opencode.json", "{}");
    mac
}

/// Returns current OpenCode client IDs with the active client first.
fn clients(snapshot: &Snapshot) -> Vec<String> {
    snapshot
        .setup_view(Vec::new())
        .installations
        .into_iter()
        .find(|entry| entry.name == "OpenCode")
        .expect("OpenCode")
        .clients
        .into_iter()
        .map(|client| client.id)
        .collect()
}

const TUI: &str = "~/.config/opencode/tui.json";

#[test]
fn a_second_window_reuses_the_scan_and_both_hear_about_a_change_after_one_read() {
    let mac = Mac::new();
    mac.home(".claude/settings.json", "{}");
    mac.home(".codex/config.toml", "model = 'fixture'\n");
    let scans = Arc::new(Scans::default());
    let first = Core::with_preferences(
        mac.roots.clone(),
        mac.data.clone(),
        Arc::new(LocalVolumes),
        scans.clone(),
    );
    assert!(open(&first).1);
    let (start, first_notes) = watch(&first);
    assert_eq!(start, WatchStart::Started);
    // Wait for the follow-up read after watch registration before counting scans.
    assert_eq!(
        first_notes.recv_timeout(SETTLED),
        Err(RecvTimeoutError::Timeout)
    );

    let before = scans.0.load(Ordering::SeqCst);
    assert!(before > 0);
    let second = first.another_window(HashMap::new());
    let (snapshot, scanned) = open(&second);
    assert!(!scanned);
    assert_eq!(
        snapshot.report(),
        first.update(Vec::new()).unwrap().snapshot.report()
    );
    let (start, second_notes) = watch(&second);
    assert_eq!(start, WatchStart::Joined);
    assert_eq!(
        second_notes.recv_timeout(SETTLED),
        Err(RecvTimeoutError::Timeout)
    );
    assert_eq!(
        scans.0.load(Ordering::SeqCst),
        before,
        "the second window shouldn't trigger another scan"
    );

    let agent = "~/.claude/agents/rev.md";
    mac.home(
        ".claude/agents/rev.md",
        "---\nname: rev\ndescription: Reviews\n---\n",
    );
    wait_for(&first, &first_notes, agent);
    wait_for(&second, &second_notes, agent);
}

#[test]
fn nothing_is_read_again_while_the_files_stay_the_same() {
    // The adapter registers ZCode's plugin file, and the scan registers it again as a source it
    // read. The order can vary. That alone mustn't count as a change in watch coverage and trigger
    // endless registration and rereading.
    let mac = Mac::new();
    let store = ".zcode/cli/plugins";
    let official = "zcode-plugins-official";
    let mut plugins = Vec::new();
    for n in 0..40 {
        let name = format!("fixture-{n}");
        let folder = format!("{store}/cache/{official}/{name}/1.0.0");
        mac.home(
            &format!("{folder}/.zcode-plugin/plugin.json"),
            &serde_json::json!({"name": name, "version": "1.0.0"}).to_string(),
        );
        plugins
            .push(serde_json::json!({ "name": name, "cachePath": mac.roots.home.join(&folder) }));
    }
    mac.home(
        &format!("{store}/marketplaces/{official}/bundled-marketplace.json"),
        &serde_json::json!({ "version": 1, "manifest": { "plugins": plugins } }).to_string(),
    );
    mac.home(".zcode/AGENTS.md", "# Fixture\n");
    mac.home(".zcode/cli/config.json", "{}");
    mac.home(".codex/config.toml", "model = 'fixture'\n");
    let scans = Arc::new(Scans::default());
    let core = Core::with_preferences(
        mac.roots.clone(),
        mac.data.clone(),
        Arc::new(LocalVolumes),
        scans.clone(),
    );
    open(&core);
    let (_, notes) = watch(&core);
    // Watch registration triggers one follow-up read. No further reads should occur.
    std::thread::sleep(SETTLED);
    let settled = scans.0.load(Ordering::SeqCst);
    std::thread::sleep(SETTLED);
    assert_eq!(scans.0.load(Ordering::SeqCst), settled);
    assert!(notes.try_recv().is_err());
}

#[test]
fn a_window_opened_during_the_first_scan_waits_for_it() {
    /// Opens a second window while the first is scanning and lets the scan proceed once the second
    /// window starts waiting.
    struct Opening {
        second: Mutex<Option<Core>>,
        result: Mutex<Option<std::thread::JoinHandle<bool>>>,
    }
    impl ScanProgress for Opening {
        fn found_tools(&self, _: Vec<ToolHeading>) {
            let second = self.second.lock().unwrap().take().expect("one scan");
            *self.result.lock().unwrap() = Some(std::thread::spawn(move || open(&second).1));
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    let mac = Mac::new();
    mac.home(".claude/settings.json", "{}");
    let first = mac.core();
    let opening = Arc::new(Opening {
        second: Mutex::new(Some(first.another_window(HashMap::new()))),
        result: Mutex::default(),
    });
    first.scan_reporting(opening.clone()).unwrap();
    let second = opening.result.lock().unwrap().take().unwrap();
    assert!(!second.join().unwrap());
}

#[test]
fn a_window_opened_while_the_files_are_read_again_shows_the_existing_result_at_once() {
    /// Opens a second window midway through the first window's reread. The test times out if the
    /// second window has to wait for the first to finish.
    struct Opening(Mutex<Option<Core>>);
    impl ScanProgress for Opening {
        fn found_tools(&self, _: Vec<ToolHeading>) {
            let Some(second) = self.0.lock().unwrap().take() else {
                return;
            };
            let (send, opened) = channel();
            std::thread::spawn(move || send.send(open(&second).1));
            assert_eq!(opened.recv_timeout(PATIENCE), Ok(false));
        }
    }
    let mac = Mac::new();
    mac.home(".claude/settings.json", "{}");
    let first = mac.core();
    open(&first);
    let opening = Arc::new(Opening(Mutex::new(Some(
        first.another_window(HashMap::new()),
    ))));
    first.scan_reporting(opening.clone()).unwrap();
    assert!(opening.0.lock().unwrap().is_none());
}

#[test]
fn choosing_a_client_leaves_the_other_window_and_its_snapshots_alone() {
    let mac = with_open_code_clients();
    let tool = ToolId::try_from("openCode".to_owned()).unwrap();
    let first = mac.core();
    let (shown, _) = open(&first);
    let (_, first_notes) = watch(&first);
    let second = first.another_window(HashMap::new());
    let (kept, _) = open(&second);
    let (_, second_notes) = watch(&second);
    let ids = clients(&shown);
    let file = shown
        .report()
        .files
        .iter()
        .find(|file| file.name == "opencode.json")
        .unwrap()
        .id
        .clone();
    assert!(!has(&shown, TUI));

    let chosen = first.select_client(tool, ids[1].clone()).unwrap();
    assert!(has(&chosen, TUI));
    assert!(shown.read_file(file.clone(), Some(tool)).is_err());
    assert!(shown.window_report().is_none() && kept.window_report().is_some());
    assert!(kept.read_file(file.clone(), Some(tool)).is_ok());
    assert!(!has(&second.update(Vec::new()).unwrap().snapshot, TUI));

    // Each window shows its own client, but both need to hear about the same change.
    mac.home(".claude/CLAUDE.md", "# Me\n");
    let after = wait_for(&first, &first_notes, "~/.claude/CLAUDE.md");
    assert!(has(&after, TUI));
    let after = wait_for(&second, &second_notes, "~/.claude/CLAUDE.md");
    assert!(!has(&after, TUI));

    // Selecting the same client in the second window reuses the first window's results directly.
    let joined = second.select_client(tool, ids[1].clone()).unwrap();
    assert!(has(&joined, TUI));
    assert!(kept.read_file(file, Some(tool)).is_err());
    assert_eq!(clients(&joined)[0], ids[1]);
}

#[test]
fn a_temporary_project_belongs_to_one_window_and_closing_it_returns_to_the_shared_scan() {
    let mac = Mac::new();
    mac.home(".claude/settings.json", "{}");
    mac.home(".codex/config.toml", "model = 'fixture'\n");
    mac.home("outside/CLAUDE.md", "Hello\n");
    let scans = Arc::new(Scans::default());
    let first = Core::with_preferences(
        mac.roots.clone(),
        mac.data.clone(),
        Arc::new(LocalVolumes),
        scans.clone(),
    );
    open(&first);
    let second = first.another_window(HashMap::new());
    let (kept, _) = open(&second);

    let preview = first
        .preview_project(mac.path("outside").display().to_string())
        .unwrap();
    let rows = preview.snapshot.project_rows(Vec::new());
    assert_eq!(rows.len(), 1);
    assert!(kept.project_rows(Vec::new()).is_empty());
    let other = second.scan().unwrap();
    assert!(other.project_rows(Vec::new()).is_empty());
    // New windows don't inherit another window's temporary project either.
    let third = first.another_window(HashMap::new());
    assert!(open(&third).0.project_rows(Vec::new()).is_empty());

    let session = preview.snapshot.setup_view(Vec::new()).preview.unwrap();
    let before = scans.0.load(Ordering::SeqCst);
    let closed = first.close_preview(session).unwrap();
    assert_eq!(scans.0.load(Ordering::SeqCst), before);
    assert!(closed.project_rows(Vec::new()).is_empty());
    assert!(preview.snapshot.project_rows(Vec::new()).is_empty());
    assert!(preview.snapshot.window_report().is_none());
    assert_eq!(
        closed.report(),
        second.update(Vec::new()).unwrap().snapshot.report()
    );
}

#[test]
fn a_window_that_has_already_left_cannot_end_another_windows_temporary_project() {
    let mac = Mac::new();
    mac.home(".claude/settings.json", "{}");
    mac.home("outside/CLAUDE.md", "Hello\n");
    let first = mac.core();
    open(&first);
    let second = first.another_window(HashMap::new());
    open(&second);
    second.retire();
    let preview = first
        .preview_project(mac.path("outside").display().to_string())
        .unwrap();
    second.retire();
    second.finish_watching();
    second.finish_watching();
    assert!(preview.snapshot.window_report().is_some());
    assert_eq!(preview.snapshot.project_rows(Vec::new()).len(), 1);
    let kept = first.scan().unwrap();
    assert_eq!(kept.project_rows(Vec::new()).len(), 1);
    first.retire();
    assert!(kept.window_report().is_none());
}

#[test]
fn a_window_opened_while_a_temporary_project_is_ending_reads_for_itself() {
    let mac = Mac::new();
    mac.home(".claude/settings.json", "{}");
    mac.home(".codex/config.toml", "model = 'fixture'\n");
    mac.home("outside/CLAUDE.md", "Hello\n");
    let during = Arc::new(During::default());
    let first = Core::with_preferences(
        mac.roots.clone(),
        mac.data.clone(),
        Arc::new(LocalVolumes),
        during.clone(),
    );
    open(&first);
    let preview = first
        .preview_project(mac.path("outside").display().to_string())
        .unwrap();
    let session = preview.snapshot.setup_view(Vec::new()).preview.unwrap();
    let second = first.another_window(HashMap::new());
    let (send, opened) = channel();
    *during.0.lock().unwrap() = Some(Box::new(move || {
        std::thread::spawn(move || {
            let (snapshot, _) = open(&second);
            let projects = snapshot.project_rows(Vec::new()).len();
            send.send((snapshot.window_report().is_some(), projects))
        });
        assert_eq!(opened.recv_timeout(PATIENCE), Ok((true, 0)));
    }));
    first.close_preview(session).unwrap();
    assert!(during.0.lock().unwrap().is_none());
}

#[test]
fn windows_resumed_together_keep_their_own_clients() {
    let mac = with_open_code_clients();
    let tool = ToolId::try_from("openCode".to_owned()).unwrap();
    let anchor = mac.core();
    let ids = clients(&open(&anchor).0);
    anchor.finish_watching();
    let chosen = anchor.another_window([(tool, ids[1].clone())].into());
    let fresh = anchor.another_window(HashMap::new());
    assert!(!has(&open(&fresh).0, TUI));
    assert!(has(&open(&chosen).0, TUI));
}

#[test]
fn closing_one_window_keeps_the_others_up_to_date() {
    let mac = Mac::new();
    mac.home(".claude/settings.json", "{}");
    let first = mac.core();
    let (gone, _) = open(&first);
    let (_, first_notes) = watch(&first);
    let second = first.another_window(HashMap::new());
    let (kept, _) = open(&second);
    let (_, notes) = watch(&second);
    let file = kept.report().files[0].id.clone();

    first.finish_watching();
    drop(first);
    assert!(gone.read_file(file.clone(), None).is_err());
    assert!(gone.window_report().is_none());
    assert!(kept.read_file(file, None).is_ok());
    mac.home(".claude/CLAUDE.md", "# Me\n");
    wait_for(&second, &notes, "~/.claude/CLAUDE.md");
    assert_eq!(
        first_notes.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Disconnected)
    );
}

#[test]
fn a_folder_added_in_one_window_reaches_the_others_without_a_file_event() {
    let mac = Mac::new();
    mac.home(".claude/settings.json", "{}");
    mac.home("other/settings.json", "{}");
    let first = mac.core();
    open(&first);
    let second = first.another_window(HashMap::new());
    let (kept, _) = open(&second);
    let (_, notes) = watch(&second);
    let added = first
        .add_folder(mac.path("other").display().to_string())
        .unwrap();
    let there = wait_for(&second, &notes, "~/other/settings.json");
    let folder = there.report().registered_folders[0].id.clone();
    let file = kept.report().files[0].id.clone();
    assert!(kept.read_file(file.clone(), None).is_ok());

    first.remove_folder(folder).unwrap();
    // After removal, old snapshots from both windows must lose the ability to open files.
    for old in [&added.snapshot, &there, &kept] {
        assert!(old.read_file(file.clone(), None).is_err());
    }
}

/// Switches clients, previews projects, changes folder registrations, refreshes, and closes windows
/// concurrently. The test times out if any step leaves windows waiting on each other.
#[test]
fn windows_working_at_the_same_time_never_block_each_other() {
    let mac = with_open_code_clients();
    mac.home("outside/CLAUDE.md", "Hello\n");
    mac.home("other/settings.json", "{}");
    let tool = ToolId::try_from("openCode".to_owned()).unwrap();
    let anchor = mac.core();
    let (snapshot, _) = open(&anchor);
    let ids = clients(&snapshot);
    let _notes = watch(&anchor);
    let (done, finished) = channel();
    for seed in 0..4_usize {
        let core = anchor.another_window(HashMap::new());
        let (ids, done) = (ids.clone(), done.clone());
        let (project, folder) = (mac.path("outside"), mac.path("other"));
        std::thread::spawn(move || {
            open(&core);
            let _notes = watch(&core);
            for step in 0..24 {
                match (seed * 7 + step * 5) % 7 {
                    0 => drop(core.select_client(tool, ids[step % 2].clone())),
                    1 => {
                        let preview = core.preview_project(project.display().to_string());
                        if let Ok(preview) = preview
                            && let Some(session) = preview.snapshot.setup_view(Vec::new()).preview
                        {
                            drop(core.close_preview(session));
                        }
                    }
                    2 => drop(core.add_folder(folder.display().to_string())),
                    3 => {
                        let snapshot = core.update(Vec::new()).unwrap().snapshot;
                        if let Some(folder) = snapshot.report().registered_folders.first() {
                            drop(core.remove_folder(folder.id.clone()));
                        }
                    }
                    4 => core.look_again(),
                    5 => {
                        // A restored window's first report must honor its own selection even while
                        // another window switches clients.
                        let resumed = core.another_window([(tool, ids[1].clone())].into());
                        assert!(has(&open(&resumed).0, TUI));
                        resumed.finish_watching();
                    }
                    _ => drop(core.scan()),
                }
                assert!(core.update(Vec::new()).is_ok());
            }
            core.finish_watching();
            assert!(core.update(Vec::new()).is_err());
            done.send(()).unwrap();
        });
    }
    drop(done);
    for _ in 0..4 {
        finished
            .recv_timeout(Duration::from_secs(60))
            .expect("one window failed or was still waiting when the timeout expired");
    }
    assert!(anchor.scan().is_ok());
}
