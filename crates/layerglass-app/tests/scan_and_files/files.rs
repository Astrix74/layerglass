use super::*;

#[test]
fn words_are_looked_for_in_the_files_of_the_setups_asked_for() {
    let mac = Mac::new();
    mac.home(".claude/CLAUDE.md", "# Me\n\nAlways use rust here.\n");
    let core = mac.core();
    let snapshot = core.scan().unwrap();
    let report = snapshot.report();
    let setup = report.tools[0].setups[0].id.clone();
    let hits = snapshot.search_text(vec![setup], vec!["rust".to_owned()]);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].line, 3);
    let none = snapshot.search_text(Vec::new(), vec!["rust".to_owned()]);
    assert!(none.is_empty());
}

#[test]
fn a_masked_value_shows_only_for_the_version_the_user_is_looking_at() {
    let mac = Mac::new();
    let key = "sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789";
    let settings = mac.home(
        ".claude/settings.json",
        &format!(r#"{{ "env": {{ "ANTHROPIC_API_KEY": "{key}" }} }}"#),
    );
    let core = mac.core();
    let snapshot = core.scan().unwrap();
    let report = snapshot.report();
    let id = file_id(&report, "~/.claude/settings.json");
    let view = snapshot.read_file(id.clone(), None).expect("opened");
    assert!(!view.text.contains(key), "the value is masked");
    let shown = snapshot
        .reveal_secret(id.clone(), 0, view.revision.clone())
        .expect("shown");
    assert_eq!(shown, key);
    assert!(matches!(
        snapshot.reveal_secret(id.clone(), 9, view.revision.clone()),
        Err(LayerglassError::UnknownSecret { index: 9, .. })
    ));
    // After a file changes, a secret index from the previous version may point to a different
    // value.
    std::fs::write(&settings, r#"{ "env": { "OTHER": "x" } }"#).expect("changed");
    assert!(matches!(
        snapshot.reveal_secret(id, 0, view.revision),
        Err(LayerglassError::FileChanged { .. })
    ));
}

#[test]
fn a_refresh_does_not_replace_an_older_snapshots_file_ids() {
    let mac = Mac::new();
    mac.home(".claude/CLAUDE.md", "# Existing\n");
    let core = mac.core();
    let old = core.scan().unwrap();
    mac.home(".claude/agents/new.md", "---\nname: new\n---\n# New\n");
    let current = core.scan().unwrap();
    let new_file = file_id(&current.report(), "~/.claude/agents/new.md");
    assert!(current.read_file(new_file.clone(), None).is_ok());
    assert!(matches!(
        old.read_file(new_file, None),
        Err(LayerglassError::UnknownFile { .. })
    ));
    assert!(
        old.report()
            .files
            .iter()
            .all(|file| file.path != "~/.claude/agents/new.md")
    );
    let update = core.update(Vec::new()).expect("updated");
    assert_eq!(
        update.snapshot.report().files.len(),
        current.report().files.len()
    );
}
