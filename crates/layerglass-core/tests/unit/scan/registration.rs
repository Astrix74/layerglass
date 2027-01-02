#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use std::fs;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use super::*;
use crate::machine::Machine;
use crate::model::{
    FileOrigin, FileState, ProviderIssue, Setup, SetupFile, SetupHow, TextHit, ToolId, ToolStatus,
};
use crate::{PreferenceKey, PreferenceValue};

impl Machine {
    fn scan(
        &self,
        preferences: Arc<dyn Preferences>,
        register: impl FnOnce(&mut Builder<'_>) -> Vec<String>,
    ) -> Scan {
        let mut builder = Builder::new(&self.roots, preferences);
        let ids = register(&mut builder);
        let tools = vec![Tool {
            id: ToolId::Codex,
            version: None,
            status: ToolStatus::ConfigurationOnly,
            setups: vec![Setup {
                id: "fixture".to_owned(),
                how: SetupHow::Default,
                home: "~/.codex".to_owned(),
                global: "~/.codex/config.toml".to_owned(),
                provider: None,
                provider_issue: Some(ProviderIssue::NoRecord),
                login: None,
                kinds: Vec::new(),
                files: ids
                    .into_iter()
                    .map(|file| SetupFile {
                        file,
                        kinds: Vec::new(),
                        idle: false,
                        linked: false,
                    })
                    .collect(),
                projects: Vec::new(),
            }],
        }];
        finish(
            &self.roots,
            builder.finish(),
            tools,
            None,
            vec![],
            Default::default(),
        )
    }
}

#[derive(Default)]
struct MemoryPreferences {
    values: Mutex<HashMap<PreferenceKey, PreferenceValue>>,
    reads: AtomicUsize,
}

impl MemoryPreferences {
    fn set(&self, key: PreferenceKey, value: Option<String>, forced: bool) {
        self.values
            .lock()
            .unwrap()
            .insert(key, PreferenceValue { value, forced });
    }
}

impl Preferences for MemoryPreferences {
    fn read(&self, key: PreferenceKey) -> Option<PreferenceValue> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        self.values
            .lock()
            .unwrap()
            .get(&key)
            .map(|value| PreferenceValue {
                value: value.value.clone(),
                forced: value.forced,
            })
    }
}

fn hits(scan: &Scan, word: &str) -> Vec<TextHit> {
    scan.search_text_until(&["fixture".to_owned()], &[word.to_owned()], None, || false)
        .hits
}

#[test]
fn xml_and_binary_plists_share_the_same_masked_json_and_secret_positions() {
    let machine = Machine::new();
    let value = plist::Value::Dictionary(
        [
            (
                "name".to_owned(),
                plist::Value::String("find-this-plist".to_owned()),
            ),
            (
                "apiKey".to_owned(),
                plist::Value::String("fixture-plist-secret".to_owned()),
            ),
        ]
        .into_iter()
        .collect(),
    );
    let mut xml = Vec::new();
    let mut binary = Vec::new();
    value.to_writer_xml(&mut xml).unwrap();
    value.to_writer_binary(&mut binary).unwrap();
    let xml_path = machine.file("managed.xml.plist", &xml);
    let binary_path = machine.file("managed.binary.plist", &binary);
    let scan = machine.scan(Arc::new(NoPreferences), |builder| {
        let ids = [
            builder.plist_file(&xml_path),
            builder.plist_file(&binary_path),
        ];
        for id in &ids {
            assert_eq!(builder.origin(id), Some(&FileOrigin::Plist));
            let opened = builder.open(id).unwrap();
            let json = opened.json().unwrap();
            let value = json.value(json.node.get("apiKey").unwrap());
            assert_eq!(value.written.as_ref().unwrap().file, *id);
            assert_eq!(value.secret, Some(0));
            assert!(!value.text.contains("fixture-plist-secret"));
        }
        ids.to_vec()
    });
    let files = &scan.report().files;
    assert_ne!(files[0].revision, files[1].revision);
    assert_eq!(
        scan.read_file(&files[0].id).unwrap().text,
        scan.read_file(&files[1].id).unwrap().text
    );
    for file in files {
        let shown = scan.read_file(&file.id).unwrap();
        assert_eq!(shown.state, FileState::Text);
        assert!(!shown.text.contains("fixture-plist-secret"));
        assert_eq!(
            scan.reveal_secret(&file.id, 0, &shown.revision).unwrap(),
            "fixture-plist-secret"
        );
    }
    assert_eq!(hits(&scan, "find-this-plist").len(), 2);
    assert!(hits(&scan, "fixture-plist-secret").is_empty());
    assert!(
        scan.watch_paths()
            .iter()
            .any(|watch| watch.path == xml_path)
    );
    assert!(
        scan.watch_paths()
            .iter()
            .any(|watch| watch.path == binary_path)
    );
}

#[test]
fn preferences_keep_the_real_identity_and_recheck_values_for_file_and_secret_reads() {
    let machine = Machine::new();
    let preferences = Arc::new(MemoryPreferences::default());
    preferences.set(
        PreferenceKey::CodexConfig,
        Some(STANDARD.encode("api_key = 'first-pref-secret'\nlabel = 'pref-visible'\n")),
        true,
    );
    let scan = machine.scan(preferences.clone(), |builder| {
        let id = builder.preference_file(PreferenceKey::CodexConfig).unwrap();
        assert_eq!(
            builder.preference_file(PreferenceKey::CodexConfig),
            Some(id.clone())
        );
        assert!(matches!(
            builder.origin(&id),
            Some(FileOrigin::Preference { forced: true, .. })
        ));
        vec![id]
    });
    assert_eq!(preferences.reads.load(Ordering::Relaxed), 1);
    let file = &scan.report().files[0];
    assert_eq!(file.name, "config_toml_base64");
    assert_eq!(file.path, "com.openai.codex / config_toml_base64");
    assert!(scan.index.by_path.is_empty());
    assert!(scan.watch_paths().is_empty());
    assert_eq!(hits(&scan, "pref-visible").len(), 1);
    assert!(hits(&scan, "first-pref-secret").is_empty());
    assert_eq!(
        scan.reveal_secret(&file.id, 0, &file.revision).unwrap(),
        "first-pref-secret"
    );
    preferences.set(
        PreferenceKey::CodexConfig,
        Some(STANDARD.encode("api_key = 'second-pref-secret'\n")),
        false,
    );
    assert!(matches!(
        scan.read_file(&file.id),
        Err(Error::FileChanged { .. })
    ));
    assert!(matches!(
        scan.reveal_secret(&file.id, 0, &file.revision),
        Err(Error::FileChanged { .. })
    ));
    let next = machine.scan(preferences, |builder| {
        vec![builder.preference_file(PreferenceKey::CodexConfig).unwrap()]
    });
    let reread = next.read_file(&file.id).unwrap();
    assert_ne!(reread.revision, file.revision);
    assert_eq!(
        next.reveal_secret(&file.id, 0, &reread.revision).unwrap(),
        "second-pref-secret"
    );
}

#[test]
fn absent_preferences_are_queried_once_and_invalid_present_values_keep_their_forced_origin() {
    let machine = Machine::new();
    let preferences = Arc::new(MemoryPreferences::default());
    preferences.set(PreferenceKey::CodexRequirements, None, true);
    let scan = machine.scan(preferences.clone(), |builder| {
        assert!(
            builder
                .preference_file(PreferenceKey::CodexConfig)
                .is_none()
        );
        assert!(
            builder
                .preference_file(PreferenceKey::CodexConfig)
                .is_none()
        );
        vec![
            builder
                .preference_file(PreferenceKey::CodexRequirements)
                .unwrap(),
        ]
    });
    assert_eq!(preferences.reads.load(Ordering::Relaxed), 2);
    let file = &scan.report().files[0];
    assert_eq!(file.state, FileState::Unreadable);
    assert!(matches!(
        file.origin,
        FileOrigin::Preference { forced: true, .. }
    ));
    assert!(scan.read_file(&file.id).unwrap().text.is_empty());
    assert!(hits(&scan, "anything").is_empty());
}

#[test]
fn metadata_policy_survives_text_registration_changes_search_and_reveal() {
    let machine = Machine::new();
    let path = machine.file("program", b"metadata-content-must-not-appear");
    let mut metadata_id = String::new();
    let scan = machine.scan(Arc::new(NoPreferences), |builder| {
        metadata_id = builder.metadata_file(&path);
        let text_id = builder.file(&path);
        assert_ne!(text_id, metadata_id);
        assert_eq!(builder.metadata_file(&path), metadata_id);
        vec![metadata_id.clone()]
    });
    let file = scan
        .report()
        .files
        .iter()
        .find(|file| file.id == metadata_id)
        .unwrap();
    assert_eq!(file.state, FileState::Binary);
    assert_eq!(
        file.bytes as usize,
        b"metadata-content-must-not-appear".len()
    );
    fs::write(&path, b"changed-metadata-content").unwrap();
    let view = scan.read_file(&metadata_id).unwrap();
    assert_eq!(view.state, FileState::Binary);
    assert!(view.text.is_empty());
    assert!(hits(&scan, "changed-metadata-content").is_empty());
    assert!(matches!(
        scan.reveal_secret(&metadata_id, 0, &file.revision),
        Err(Error::NotText { .. })
    ));
}

#[test]
fn duplicate_disk_representations_choose_the_parsed_reference_deterministically() {
    let machine = Machine::new();
    let path = machine.file("managed.plist", b"<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>model</key><string>demo</string></dict></plist>");
    let mut plist_id = String::new();
    let scan = machine.scan(Arc::new(NoPreferences), |builder| {
        let metadata = builder.metadata_file(&path);
        let raw = builder.file(&path);
        plist_id = builder.plist_file(&path);
        vec![metadata, raw, plist_id.clone()]
    });
    assert_eq!(scan.index.by_path.get(&path), Some(&plist_id));
    assert_eq!(
        scan.watch_paths()
            .iter()
            .filter(|watch| watch.path == path)
            .count(),
        1
    );
}

#[test]
fn deferred_registered_text_is_masked_on_demand_and_invalidated_on_change() {
    let machine = Machine::new();
    fs::create_dir_all(machine.roots.home.join(".config/opencode")).unwrap();
    let path = machine.file(
        ".config/opencode/opencode.json",
        br#"{"name":"visible","token":"sensitive-value"}"#,
    );
    // Run a real scan first to get verified source registrations, then test deferred reading with a
    // limited budget.
    let original = crate::scan(&machine.roots);
    let file = original
        .report()
        .files
        .iter()
        .find(|f| f.path == "~/.config/opencode/opencode.json")
        .unwrap();
    let source = original.files[&file.id].source.clone();
    assert!(matches!(
        source,
        crate::sources::resource::Source::Disk {
            policy: crate::sources::resource::ReadPolicy::Registered(_, Some(_)),
            ..
        }
    ));
    let snapshot = machine.scan(Arc::new(NoPreferences), |builder| {
        builder.preview_bytes_left = 1;
        let id = builder.source(source, None, false);
        assert!(builder.text(&id).is_none());
        vec![id]
    });
    let id = &snapshot.report().files[0].id;
    assert!(snapshot.files[id].deferred);
    let text = snapshot.read_file(id).unwrap().text;
    assert!(text.contains("visible"));
    assert!(!text.contains("sensitive-value"));
    fs::write(path, "{}").unwrap();
    assert!(snapshot.read_file(id).is_err());
}

#[test]
fn a_large_script_in_a_plugin_is_read_when_searched_or_opened() {
    let machine = Machine::new();
    let root = ".codex/plugins/kit";
    let line = "const label = 'visible';\n";
    let token = "const key = 'sk-ant-api03-fixture0123456789abcdefghij';\n";
    let large = format!("{token}{}", line.repeat(4096));
    let mut image = b"\x89PNG\0".to_vec();
    image.resize(100 * 1024, 1);
    fs::create_dir_all(machine.roots.home.join(root)).unwrap();
    machine.file(&format!("{root}/large.js"), large.as_bytes());
    machine.file(&format!("{root}/small.js"), line.as_bytes());
    machine.file(&format!("{root}/large.md"), line.repeat(4096).as_bytes());
    machine.file(&format!("{root}/image.dat"), &image);
    let folder = machine.roots.home.join(root);
    let snapshot = machine.scan(Arc::new(NoPreferences), |builder| {
        ["large.js", "small.js", "large.md", "image.dat"]
            .map(|name| builder.folder_file(&folder.join(name), &folder).unwrap())
            .to_vec()
    });
    let file = |name: &str| {
        let files = &snapshot.report().files;
        files.iter().find(|file| file.name == name).unwrap()
    };
    let large = file("large.js");
    assert_eq!((large.state, large.lines), (FileState::Text, 0));
    assert_eq!(file("small.js").lines, 1);
    assert_eq!(file("large.md").lines, 4096);
    let image = file("image.dat");
    assert_eq!((image.state, image.bytes), (FileState::Binary, 100 * 1024));
    let text = snapshot.read_file(&large.id).unwrap().text;
    assert!(text.contains("visible"));
    assert!(!text.contains("sk-ant-api03"));
    let found = hits(&snapshot, "label");
    assert!(found.iter().any(|hit| hit.file == large.id));
}

#[test]
fn a_large_file_with_another_encoding_is_binary_from_the_start() {
    let machine = Machine::new();
    let folder = machine.roots.home.join("kit");
    fs::create_dir_all(&folder).unwrap();
    machine.file("kit/latin.txt", &b"caf\xe9 ".repeat(20_000));
    machine.file(
        "kit/wide.txt",
        "caf\u{e9}\u{4f60}".repeat(20_000).as_bytes(),
    );
    let snapshot = machine.scan(Arc::new(NoPreferences), |builder| {
        ["latin.txt", "wide.txt"]
            .map(|name| builder.folder_file(&folder.join(name), &folder).unwrap())
            .to_vec()
    });
    let state = |name: &str| {
        let files = &snapshot.report().files;
        files.iter().find(|file| file.name == name).unwrap().state
    };
    assert_eq!(state("latin.txt"), FileState::Binary);
    assert_eq!(state("wide.txt"), FileState::Text);
}

#[cfg(target_os = "macos")]
fn read_during(path: &std::path::Path, act: impl FnOnce()) -> bool {
    use std::time::{Duration, UNIX_EPOCH};
    let long_ago = UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    let file = fs::File::options().write(true).open(path).unwrap();
    file.set_times(fs::FileTimes::new().set_accessed(long_ago))
        .unwrap();
    act();
    fs::metadata(path).unwrap().accessed().unwrap() != long_ago
}

#[test]
#[cfg(target_os = "macos")]
fn a_link_moved_after_the_scan_is_refused_without_reading_its_new_target() {
    let machine = Machine::new();
    let first = machine.file("first.md", b"first");
    let other = machine.file("other.md", b"other");
    let link = machine.roots.home.join("link.md");
    std::os::unix::fs::symlink(&first, &link).unwrap();
    let snapshot = machine.scan(Arc::new(NoPreferences), |builder| vec![builder.file(&link)]);
    let id = snapshot.report().files[0].id.clone();
    fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(&other, &link).unwrap();
    assert!(read_during(&other, || drop(fs::read(&other).unwrap())));
    assert!(!read_during(&other, || {
        assert!(snapshot.read_file(&id).is_err());
        assert!(hits(&snapshot, "other").is_empty());
    }));
}
