#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::*;
use crate::fixture::*;
use crate::model::{Conflicts, Reach};
use std::{
    fs,
    hash::RandomState,
    os::unix::fs::{PermissionsExt, symlink},
};

fn undo(
    db: &Connection,
    id: &str,
    conflicts: Conflicts,
    seed: &RandomState,
) -> Result<Option<crate::model::UndoConflicts>, ReviewError> {
    match prepare_undo(db, id, conflicts, seed)? {
        Undo::Ask(conflicts) => Ok(Some(conflicts)),
        Undo::Ready(restore) => {
            restore.apply(db, id)?;
            Ok(None)
        }
    }
}

fn database() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(include_str!("../../src/store/schema.sql"))
        .unwrap();
    db.execute("INSERT INTO suggestions VALUES ('s','{}')", [])
        .unwrap();
    db
}

#[test]
fn file_differences_omit_only_the_patch_header_and_keep_mode_changes() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let request = acceptance(dir.path());
    fs::create_dir(&request.folder).unwrap();
    let file = request.folder.join("rule");
    for (before, after, body) in [
        (
            "-- original\n",
            "++ modified\n",
            "@@ -1 +1 @@\n--- original\n+++ modified\n",
        ),
        ("unchanged\n", "unchanged\n", ""),
    ] {
        let db = database();
        fs::write(&file, before).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        let attempt = backup(&db, &roots, &request, &[plan("rule")]).unwrap();
        fs::write(&file, after).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
        finish(&db, "s", &attempt, false).unwrap();
        let change = inspect(&db, "s").unwrap().remove(0);
        assert_eq!(change.diff, format!("old mode 0644\nnew mode 0600\n{body}"));
        assert_eq!(change.added, u32::from(before != after));
        assert_eq!(change.removed, change.added);
    }
}

#[test]
fn plist_differences_hide_secrets_and_binary_contents() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let request = acceptance(dir.path());
    fs::create_dir(&request.folder).unwrap();
    let file = request.folder.join("settings.plist");
    let xml = |theme: &str| {
        format!(
            "<plist><dict>\n<key>apiKey</key>\n<string>synthetic-password</string>\n<key>theme</key>\n<string>{theme}</string>\n</dict></plist>\n"
        )
        .into_bytes()
    };
    let binary = |last: u8| [b"bplist00\0apiKeysynthetic-password".as_slice(), &[last]].concat();
    for (before, after, later, shown) in [
        (
            xml("light"),
            xml("dark"),
            xml("blue"),
            "+<string>dark</string>",
        ),
        (binary(1), binary(2), binary(3), "Binary files differ\n"),
    ] {
        let db = database();
        fs::write(&file, before).unwrap();
        let attempt = backup(&db, &roots, &request, &[plan("settings.plist")]).unwrap();
        fs::write(&file, after).unwrap();
        finish(&db, "s", &attempt, false).unwrap();
        let change = inspect(&db, "s").unwrap().remove(0);
        assert!(change.diff.contains(shown), "{}", change.diff);
        assert!(!change.diff.contains("synthetic-password"));
        fs::write(&file, later).unwrap();
        let found = undo(&db, "s", Conflicts::Ask, &RandomState::new())
            .unwrap()
            .expect("the later edit conflicts");
        let UndoState::Conflict { diff } = &found.files[0].undo else {
            panic!("conflict")
        };
        assert!(
            !diff.is_empty() && !diff.contains("synthetic-password"),
            "{diff}"
        );
    }
}

#[test]
fn renamed_keys_keep_the_same_value_hidden_on_both_sides() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let request = acceptance(dir.path());
    fs::create_dir(&request.folder).unwrap();
    for (name, before) in [
        (
            "settings.plist",
            "<dict>\n<key>apiKey</key>\n<string>sampleA</string>\n<key>theme</key><string>dark</string>\n</dict>\n",
        ),
        (
            "settings.json",
            "{\n  \"apiKey\": [\n    \"sampleA\"\n  ],\n  \"theme\": \"dark\"\n}\n",
        ),
        (
            "settings.toml",
            "apiKey = [\n  'sampleA'\n]\ntheme = 'dark'\n",
        ),
        ("settings.yaml", "apiKey:\n  - sampleA\ntheme: dark\n"),
        ("settings.json", r#"{"apiKey":"sampleA","theme":"dark"}"#),
        ("settings.toml", "apiKey = 'sampleA'\ntheme = 'dark'\n"),
        ("settings.yaml", "apiKey: sampleA\ntheme: dark\n"),
    ] {
        let file = request.folder.join(name);
        let changed = before.replace("apiKey", "setting");
        for (old, new) in [(before, changed.as_str()), (changed.as_str(), before)] {
            let db = database();
            fs::write(&file, old).unwrap();
            let attempt = backup(&db, &roots, &request, &[plan(name)]).unwrap();
            fs::write(&file, new).unwrap();
            finish(&db, "s", &attempt, false).unwrap();
            let change = inspect(&db, "s").unwrap().remove(0);
            assert!(!change.diff.contains("sampleA"), "{name} {}", change.diff);
            assert!(
                change.diff.contains("setting") && change.diff.contains("apiKey"),
                "{}",
                change.diff
            );
            assert!(change.diff.contains("dark"), "{}", change.diff);
        }
    }
    // Insertions and deletions shift line numbers. Propagate masking only between aligned values so
    // identical text in other fields and new values stay readable.
    let name = "settings.plist";
    let file = request.folder.join(name);
    let old = "<dict>\n<key>apiKey</key>\n<string>sampleA</string>\n<key>password</key><string>sampleB</string>\n<key>theme</key>\n<string>sampleA</string>\n</dict>\n";
    let new = "<dict>\n<key>extra</key><true/>\n<key>title</key>\n<string>sampleA</string>\n<key>mode</key><string>new-sampleB</string>\n<key>theme</key>\n<string>sampleA</string>\n</dict>\n";
    for (before, after) in [(old, new), (new, old)] {
        let db = database();
        fs::write(&file, before).unwrap();
        let attempt = backup(&db, &roots, &request, &[plan(name)]).unwrap();
        fs::write(&file, after).unwrap();
        finish(&db, "s", &attempt, false).unwrap();
        let diff = inspect(&db, "s").unwrap().remove(0).diff;
        assert_eq!(diff.matches("sampleA").count(), 1, "{diff}");
        assert!(diff.contains("new-sampleB"), "{diff}");
        assert!(!diff.contains("<string>sampleB"), "{diff}");
    }
}

#[test]
fn binary_files_are_never_merged_line_by_line() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let request = acceptance(dir.path());
    fs::create_dir(&request.folder).unwrap();
    let file = request.folder.join("settings.plist");
    // The three versions merge cleanly line by line, but the result is no longer a valid plist.
    let version = |first: &str, last: &str| {
        let mut bytes = b"bplist00\0".to_vec();
        bytes.extend(format!("header\n\n{first}\nnotes\nline\n{last}\n\nend").into_bytes());
        bytes
    };
    let (before, after, later) = (version("A1", "B"), version("A", "B"), version("A", "B2"));
    assert!(diffy::merge_bytes(&after, &later, &before).is_ok());
    for (current, blocked) in [(&later, true), (&after, false)] {
        let db = database();
        fs::write(&file, &before).unwrap();
        let attempt = backup(&db, &roots, &request, &[plan("settings.plist")]).unwrap();
        fs::write(&file, &after).unwrap();
        finish(&db, "s", &attempt, false).unwrap();
        fs::write(&file, current).unwrap();
        let asked = undo(&db, "s", Conflicts::Ask, &RandomState::new()).unwrap();
        assert_eq!(asked.is_some(), blocked);
        let expected = if blocked { current } else { &before };
        assert_eq!(&fs::read(&file).unwrap(), expected);
        // Keep the backup while waiting for the user's decision.
        assert_eq!(inspect(&db, "s").unwrap().is_empty(), !blocked);
    }
}

#[test]
fn restoring_a_binary_file_by_hand_leaves_nothing_to_confirm() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let request = acceptance(dir.path());
    fs::create_dir(&request.folder).unwrap();
    let rule = request.folder.join("rule");
    // Never merge binary files line by line. Still recognize identical contents.
    let original = b"bplist00\0before";
    fs::write(&rule, original).unwrap();
    fs::set_permissions(&rule, fs::Permissions::from_mode(0o644)).unwrap();
    let db = database();
    let attempt = backup(&db, &roots, &request, &[plan("rule")]).unwrap();
    fs::write(&rule, b"bplist00\0after").unwrap();
    assert_eq!(finish(&db, "s", &attempt, false).unwrap().count, 1);
    // The user restores the original contents manually and tightens permissions.
    fs::write(&rule, original).unwrap();
    fs::set_permissions(&rule, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(
        undo(&db, "s", Conflicts::Ask, &RandomState::new())
            .unwrap()
            .is_none()
    );
    assert_eq!(fs::read(&rule).unwrap(), original);
    assert_eq!(
        fs::metadata(&rule).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

#[test]
fn only_plans_and_reported_edits_count_and_original_bytes_return() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let mut request = acceptance(dir.path());
    let folder = &request.folder;
    fs::create_dir(folder).unwrap();
    let original = b"first\r\nAPI_KEY=synthetic_password\r\nlast";
    let file = folder.join("real");
    fs::write(&file, original).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o751)).unwrap();
    symlink("real", folder.join("rule")).unwrap();
    fs::write(folder.join("removed"), b"").unwrap();
    fs::write(folder.join("unrelated"), b"mine").unwrap();
    request.own_files = vec![folder.join("removed"), folder.join("unrelated")];
    let db = database();
    let seed = RandomState::new();
    let attempt = backup(
        &db,
        &roots,
        &request,
        &[plan("rule"), plan("created"), plan("unchanged")],
    )
    .unwrap();
    fs::write(&file, b"second\n").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    fs::write(folder.join("created"), b"new").unwrap();
    fs::write(folder.join("other"), b"additional").unwrap();
    fs::write(folder.join("unrelated"), b"someone else").unwrap();
    fs::remove_file(folder.join("removed")).unwrap();
    edited(&db, &roots, &request, Path::new("removed")).unwrap();
    edited(&db, &roots, &request, Path::new("other")).unwrap();
    assert_eq!(finish(&db, "s", &attempt, false).unwrap().count, 4);
    let changes = inspect(&db, "s").unwrap();
    assert_eq!(changes.len(), 4);
    assert!(!format!("{changes:?}").contains("synthetic_password"));
    assert!(changes.iter().any(|f| f.path == "other"
        && f.undo == UndoState::NoBackup
        && f.diff.is_empty()
        && f.added == 0
        && f.removed == 0
        && !f.ours
        && f.before == crate::model::FileBefore::Unknown));
    assert!(undo(&db, "s", Conflicts::Ask, &seed).unwrap().is_none());
    assert_eq!(fs::read(&file).unwrap(), original);
    assert_eq!(
        fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o751
    );
    assert!(folder.join("rule").is_symlink());
    assert!(!folder.join("created").exists());
    assert!(folder.join("removed").exists());
    assert_eq!(fs::read(folder.join("unrelated")).unwrap(), b"someone else");
    assert_eq!(fs::read(folder.join("other")).unwrap(), b"additional");
    assert!(Record::list(&db, "s").unwrap().is_empty());
}

#[test]
fn merge_preserves_later_work_conflicts_block_all_files_and_link_replacement_is_refused() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let request = acceptance(dir.path());
    let folder = &request.folder;
    fs::create_dir(folder).unwrap();
    let one = folder.join("a");
    let two = folder.join("b");
    let db = database();
    let seed = RandomState::new();
    for restore in [true, false] {
        fs::write(&one, "original\nuntouched\nend").unwrap();
        fs::write(&two, "old").unwrap();
        let attempt = backup(&db, &roots, &request, &[plan("a"), plan("b")]).unwrap();
        fs::write(&one, "applied\nuntouched\nend").unwrap();
        fs::write(&two, "new").unwrap();
        finish(&db, "s", &attempt, false).unwrap();
        fs::write(&one, "applied\nuntouched\nlater").unwrap();
        fs::remove_file(&two).unwrap();
        symlink(&one, &two).unwrap();
        assert!(matches!(
            &inspect(&db, "s").unwrap()[1].undo,
            UndoState::Unavailable { .. }
        ));
        assert!(
            matches!(undo(&db, "s", Conflicts::Ask, &seed),Err(crate::ReviewError::CannotUndo{path,..}) if path=="b")
        );
        fs::remove_file(&two).unwrap();
        fs::write(&two, "conflict").unwrap();
        let blocked = undo(&db, "s", Conflicts::Ask, &seed).unwrap().unwrap();
        assert_eq!(blocked.files.len(), 1);
        assert!(
            matches!(&blocked.files[0].undo,UndoState::Conflict{diff} if diff.contains("conflict"))
        );
        assert_eq!(
            fs::read_to_string(&one).unwrap(),
            "applied\nuntouched\nlater"
        );
        let seen = blocked.seen;
        let conflict = if restore {
            Conflicts::Restore { seen }
        } else {
            Conflicts::Keep { seen }
        };
        assert!(undo(&db, "s", conflict, &seed).unwrap().is_none());
        assert_eq!(
            fs::read_to_string(&one).unwrap(),
            "original\nuntouched\nlater"
        );
        assert_eq!(
            fs::read_to_string(&two).unwrap(),
            if restore { "old" } else { "conflict" }
        );
    }
}

#[test]
fn proposed_paths_must_stay_in_the_right_folder() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let project = dir.path().join("project");
    let global = dir.path().join(".codex");
    fs::create_dir(&project).unwrap();
    fs::create_dir(&global).unwrap();
    symlink(&global, project.join("out")).unwrap();
    for path in [
        "../project/a",
        "../.codex/foo",
        "out/new",
        "/tmp/foo",
        "./",
        "auth.json",
        "~/.codex/foo",
    ] {
        assert!(
            planned(&roots, &project, Reach::Project, path, Allowed::default()).is_none(),
            "{path}"
        );
    }
    assert!(
        planned(
            &roots,
            &global,
            Reach::Global,
            "~/.codex/AGENTS.md",
            Allowed::default()
        )
        .is_some()
    );
    assert!(
        planned(
            &roots,
            &global,
            Reach::Global,
            "~/project/AGENTS.md",
            Allowed::default()
        )
        .is_none()
    );
    assert!(
        planned(
            &roots,
            &project,
            Reach::Project,
            ".codex/AGENTS.md",
            Allowed::default()
        )
        .is_some()
    );
}

#[test]
fn a_global_change_can_use_the_personal_places_outside_the_configuration_folder() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let mut input = acceptance(dir.path());
    input.reach = Reach::Global;
    input.folder = input.agent.home.clone();
    input.agent.places = vec!["~/.gemini/GEMINI.md", "~/.agents/skills/<name>/SKILL.md"];
    fs::create_dir(&input.folder).unwrap();
    let check = |path: &str, reach| {
        let allowed = Allowed {
            own: &[],
            places: &input.agent.places,
        };
        planned(&roots, &input.folder, reach, path, allowed).is_some()
    };
    let (rule, skill) = ("~/.gemini/GEMINI.md", "~/.agents/skills/check/SKILL.md");
    assert!(!check(rule, Reach::Global) && !check(skill, Reach::Global));
    fs::create_dir(dir.path().join(".gemini")).unwrap();
    fs::create_dir(dir.path().join(".agents")).unwrap();
    assert!(check(rule, Reach::Global) && check(skill, Reach::Global));
    assert!(check("~/.agents/skills/check/run.sh", Reach::Global));
    for path in [
        "~/.gemini/oauth_creds.json",
        "~/.gemini/other.md",
        "~/.agents/AGENTS.md",
        "~/.agents/skills",
        "~/.agents/skills/check/auth.json",
        "~/GEMINI.md",
    ] {
        assert!(!check(path, Reach::Global), "{path}");
    }
    assert!(!check(rule, Reach::Project));
    let db = database();
    let attempt = backup(&db, &roots, &input, &[plan(rule), plan(skill)]).unwrap();
    let real = local_path(dir.path()).unwrap();
    assert_eq!(attempt.also, [real.join(".gemini"), real.join(".agents")]);
    let created = dir.path().join(".agents/skills/check");
    fs::create_dir_all(&created).unwrap();
    fs::write(created.join("SKILL.md"), "new").unwrap();
    fs::write(dir.path().join(".gemini/GEMINI.md"), "new").unwrap();
    assert_eq!(finish(&db, "s", &attempt, false).unwrap().files.len(), 2);
    undo(&db, "s", Conflicts::Ask, &RandomState::new()).unwrap();
    assert!(!dir.path().join(".agents/skills").exists());
    assert!(!dir.path().join(".gemini/GEMINI.md").exists());
}

#[test]
fn unreadable_own_file_does_not_prevent_a_change_and_stays_unbacked() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let mut request = acceptance(dir.path());
    fs::create_dir(&request.folder).unwrap();
    let unbacked = request.folder.join("linked");
    fs::write(&unbacked, "before").unwrap();
    fs::hard_link(&unbacked, request.folder.join("alias")).unwrap();
    request.own_files.push(unbacked.clone());
    let db = database();
    let seed = RandomState::new();
    let attempt = backup(&db, &roots, &request, &[plan("rule")]).unwrap();
    fs::write(&unbacked, "later").unwrap();
    edited(&db, &roots, &request, &unbacked).unwrap();
    fs::write(request.folder.join("rule"), "new").unwrap();
    finish(&db, "s", &attempt, false).unwrap();
    assert!(
        inspect(&db, "s")
            .unwrap()
            .iter()
            .any(|f| f.path == "linked" && f.undo == UndoState::NoBackup)
    );
    fs::remove_file(request.folder.join("rule")).unwrap();
    assert!(release_originals(&db, "s").unwrap().is_some());
    assert_eq!(Record::list(&db, "s").unwrap().len(), 2);
    undo(&db, "s", Conflicts::Ask, &seed).unwrap();
    assert_eq!(fs::read_to_string(unbacked).unwrap(), "later");
}

#[test]
fn project_links_need_a_registered_entry_and_neither_scope_can_target_credentials() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let mut input = acceptance(dir.path());
    let project = &input.folder;
    fs::create_dir(project).unwrap();
    fs::create_dir(&input.agent.home).unwrap();
    let source = dir.path().join("dotfiles");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("guide"), "initial").unwrap();
    let entry = project.join("AGENTS.md");
    symlink(source.join("guide"), &entry).unwrap();
    assert!(
        planned(
            &roots,
            project,
            Reach::Project,
            "AGENTS.md",
            Allowed::default()
        )
        .is_none()
    );
    input.own_files.push(entry.clone());
    let db = database();
    assert_eq!(
        backup(&db, &roots, &input, &[plan("AGENTS.md")])
            .unwrap()
            .also,
        [local_path(&source).unwrap()]
    );
    symlink(source.join("auth.json"), input.agent.home.join("rule")).unwrap();
    assert!(
        planned(
            &roots,
            &input.agent.home,
            Reach::Global,
            "~/.codex/rule",
            Allowed::default()
        )
        .is_none()
    );
    symlink(source.join("auth.json"), project.join("credential")).unwrap();
    assert!(
        planned(
            &roots,
            project,
            Reach::Project,
            "credential",
            Allowed {
                own: &[project.join("credential")],
                places: &[]
            }
        )
        .is_none()
    );
}

#[test]
fn restoring_one_conflict_does_not_discard_a_later_edit_in_another_file() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let request = acceptance(dir.path());
    fs::create_dir(&request.folder).unwrap();
    let a = request.folder.join("a.md");
    let b = request.folder.join("b.md");
    fs::write(&a, "a before").unwrap();
    fs::write(&b, "b before").unwrap();
    let db = database();
    let seed = RandomState::new();
    let attempt = backup(
        &db,
        &reading(dir.path()).roots,
        &request,
        &[plan("a.md"), plan("b.md")],
    )
    .unwrap();
    fs::write(&a, "a applied").unwrap();
    fs::write(&b, "b applied").unwrap();
    finish(&db, "s", &attempt, false).unwrap();
    fs::write(&a, "a later").unwrap();
    let conflicts = undo(&db, "s", Conflicts::Ask, &seed).unwrap().unwrap();
    assert_eq!(conflicts.files.len(), 1);
    assert_eq!(conflicts.files[0].path, "a.md");
    fs::write(&b, "b while deciding").unwrap();
    let conflicts = undo(
        &db,
        "s",
        Conflicts::Restore {
            seen: conflicts.seen,
        },
        &seed,
    )
    .unwrap()
    .unwrap();
    assert_eq!(conflicts.files.len(), 2);
    assert_eq!(fs::read_to_string(&a).unwrap(), "a later");
    assert_eq!(fs::read_to_string(&b).unwrap(), "b while deciding");
    fs::write(&a, "a again").unwrap();
    let conflicts = undo(
        &db,
        "s",
        Conflicts::Keep {
            seen: conflicts.seen,
        },
        &seed,
    )
    .unwrap()
    .unwrap();
    assert_eq!(conflicts.files.len(), 2);
    assert!(
        matches!(&conflicts.files[0].undo, UndoState::Conflict {diff} if diff.contains("a again"))
    );
    assert_eq!(Record::list(&db, "s").unwrap().len(), 2);
    assert!(
        undo(
            &db,
            "s",
            Conflicts::Keep {
                seen: conflicts.seen
            },
            &seed
        )
        .unwrap()
        .is_none()
    );
    assert_eq!(fs::read_to_string(&a).unwrap(), "a again");
    assert_eq!(fs::read_to_string(&b).unwrap(), "b while deciding");
    assert!(Record::list(&db, "s").unwrap().is_empty());
}

#[test]
fn undoing_another_file_preserves_the_backup_of_an_oversized_result() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let request = acceptance(dir.path());
    fs::create_dir(&request.folder).unwrap();
    let a = request.folder.join("a.md");
    let b = request.folder.join("b.md");
    fs::write(&a, "a before").unwrap();
    fs::write(&b, "b before").unwrap();
    let db = database();
    let seed = RandomState::new();
    let attempt = backup(
        &db,
        &reading(dir.path()).roots,
        &request,
        &[plan("a.md"), plan("b.md")],
    )
    .unwrap();
    fs::File::create(&a)
        .unwrap()
        .set_len(16 * 1024 * 1024 + 1)
        .unwrap();
    fs::write(&b, "b applied").unwrap();
    assert_eq!(finish(&db, "s", &attempt, false).unwrap().count, 2);
    assert!(!recover(&db, "s").unwrap().unwrap().is_empty());
    assert!(matches!(retry(&db, "s"), Err(ReviewError::UndoFirst)));
    let blocked = undo(&db, "s", Conflicts::Ask, &seed).unwrap().unwrap();
    assert_eq!(blocked.files.len(), 1);
    assert!(matches!(&blocked.files[0].undo, UndoState::Conflict {diff} if !diff.is_empty()));
    let saved = Record::list(&db, "s").unwrap();
    assert_eq!(saved.len(), 2);
    assert!(saved[0].backed && !saved[0].verified);
    assert_eq!(saved[0].before.as_ref().unwrap().bytes, b"a before");
    assert_eq!(fs::read_to_string(&b).unwrap(), "b applied");
    fs::File::create(&a)
        .unwrap()
        .set_len(16 * 1024 * 1024 + 2)
        .unwrap();
    let blocked = undo(&db, "s", Conflicts::Restore { seen: blocked.seen }, &seed)
        .unwrap()
        .unwrap();
    assert_eq!(blocked.files.len(), 1);
    assert_eq!(fs::read_to_string(&b).unwrap(), "b applied");
    assert!(
        undo(&db, "s", Conflicts::Restore { seen: blocked.seen }, &seed)
            .unwrap()
            .is_none()
    );
    assert_eq!(fs::read(&a).unwrap(), b"a before");
    assert_eq!(fs::read(&b).unwrap(), b"b before");
    assert!(Record::list(&db, "s").unwrap().is_empty());
}

#[test]
fn retries_count_only_current_edits_and_undo_restores_the_first_version() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let mut request = acceptance(dir.path());
    fs::create_dir(&request.folder).unwrap();
    let rule = request.folder.join("rule");
    let extra = request.folder.join("extra");
    let original = b"original\r\n";
    fs::write(&rule, original).unwrap();
    fs::set_permissions(&rule, fs::Permissions::from_mode(0o600)).unwrap();
    fs::write(&extra, "other").unwrap();
    request.own_files.push(extra.clone());
    let db = database();
    let attempt = backup(&db, &roots, &request, &[plan("rule")]).unwrap();
    fs::write(&rule, "partial").unwrap();
    fs::remove_file(&extra).unwrap();
    edited(&db, &roots, &request, &extra).unwrap();
    assert_eq!(finish(&db, "s", &attempt, false).unwrap().count, 2);
    for report in [false, true] {
        let attempt = backup(&db, &roots, &request, &[plan("rule")]).unwrap();
        if report {
            edited(&db, &roots, &request, &extra).unwrap();
        }
        assert_eq!(finish(&db, "s", &attempt, false).unwrap().count, 0);
        assert_eq!(inspect(&db, "s").unwrap().len(), 2);
    }
    let attempt = backup(&db, &roots, &request, &[plan("rule")]).unwrap();
    fs::set_permissions(&rule, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(finish(&db, "s", &attempt, false).unwrap().count, 1);
    let attempt = backup(&db, &roots, &request, &[plan("rule")]).unwrap();
    fs::write(&rule, "complete").unwrap();
    assert_eq!(finish(&db, "s", &attempt, false).unwrap().count, 1);
    assert!(
        undo(&db, "s", Conflicts::Ask, &RandomState::new())
            .unwrap()
            .is_none()
    );
    assert_eq!(fs::read(&rule).unwrap(), original);
    assert_eq!(
        fs::metadata(&rule).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(fs::read(&extra).unwrap(), b"other");
}

#[test]
fn interrupted_attempt_lists_only_differences_and_can_retry_when_already_restored() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let request = acceptance(dir.path());
    fs::create_dir(&request.folder).unwrap();
    let a = request.folder.join("a");
    let b = request.folder.join("b");
    fs::write(&a, "same").unwrap();
    fs::write(&b, "old").unwrap();
    fs::set_permissions(&b, fs::Permissions::from_mode(0o600)).unwrap();
    let db = database();
    backup(
        &db,
        &roots,
        &request,
        &[plan("a"), plan("b"), plan("absent")],
    )
    .unwrap();
    fs::set_permissions(&b, fs::Permissions::from_mode(0o700)).unwrap();
    recover(&db, "s").unwrap();
    let listed = inspect(&db, "s").unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].path, "b");
    assert!(matches!(retry(&db, "s"), Err(ReviewError::UndoFirst)));
    assert!(matches!(listed[0].undo, UndoState::Conflict { .. }));
    assert_eq!(Record::list(&db, "s").unwrap().len(), 3);
    let seed = RandomState::new();
    let blocked = undo(&db, "s", Conflicts::Ask, &seed).unwrap().unwrap();
    assert_eq!(blocked.files.len(), 1);
    fs::write(&a, "written after viewing the conflict").unwrap();
    let blocked = undo(&db, "s", Conflicts::Restore { seen: blocked.seen }, &seed)
        .unwrap()
        .unwrap();
    assert_eq!(blocked.files.len(), 2);
    assert_eq!(blocked.files[0].path, "a");
    assert!(
        blocked.files[0]
            .diff
            .contains("+written after viewing the conflict")
    );
    assert_eq!(
        fs::metadata(&b).unwrap().permissions().mode() & 0o777,
        0o700
    );
    fs::write(&a, "same").unwrap();
    fs::set_permissions(&b, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(inspect(&db, "s").unwrap().is_empty());
    assert!(retry(&db, "s").is_ok());
    assert!(
        undo(&db, "s", Conflicts::Restore { seen: blocked.seen }, &seed)
            .unwrap()
            .is_none()
    );
    assert!(Record::list(&db, "s").unwrap().is_empty());
}

#[test]
fn retrying_a_partial_undo_skips_the_file_already_restored() {
    use std::os::unix::fs::MetadataExt;
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let request = acceptance(dir.path());
    let nested = request.folder.join("sub");
    fs::create_dir_all(&nested).unwrap();
    let a = request.folder.join("a");
    let b = nested.join("b");
    fs::write(&a, "first original").unwrap();
    fs::write(&b, "second original").unwrap();
    let db = database();
    backup(&db, &roots, &request, &[plan("a"), plan("sub/b")]).unwrap();
    fs::write(&a, "applied").unwrap();
    fs::remove_file(&b).unwrap();
    fs::remove_dir(&nested).unwrap();
    let seed = RandomState::new();
    let blocked = undo(&db, "s", Conflicts::Ask, &seed).unwrap().unwrap();
    assert_eq!(blocked.files.len(), 2);
    assert!(matches!(
        undo(&db, "s", Conflicts::Restore {seen: blocked.seen}, &seed),
        Err(ReviewError::CannotUndo { path, .. }) if path == "sub/b"
    ));
    assert_eq!(fs::read_to_string(&a).unwrap(), "first original");
    let inode = fs::metadata(&a).unwrap().ino();
    assert_eq!(Record::list(&db, "s").unwrap().len(), 1);
    fs::create_dir(&nested).unwrap();
    let blocked = undo(&db, "s", Conflicts::Ask, &seed).unwrap().unwrap();
    assert_eq!(blocked.files.len(), 1);
    assert_eq!(blocked.files[0].path, "sub/b");
    assert!(
        undo(&db, "s", Conflicts::Restore { seen: blocked.seen }, &seed)
            .unwrap()
            .is_none()
    );
    assert_eq!(fs::metadata(&a).unwrap().ino(), inode);
    assert_eq!(fs::read_to_string(&b).unwrap(), "second original");
    assert!(Record::list(&db, "s").unwrap().is_empty());
}

#[test]
fn a_rolled_back_unused_prebackup_does_not_block_reopening_an_unchanged_attempt() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let mut request = acceptance(dir.path());
    fs::create_dir_all(&request.folder).unwrap();
    let extra = request.folder.join("extra");
    fs::write(&extra, "unrelated").unwrap();
    request.own_files.push(extra.clone());
    let mut db = database();
    let attempt = backup(&db, &roots, &request, &[plan("rule")]).unwrap();
    let tx = db.transaction().unwrap();
    assert_eq!(finish(&tx, "s", &attempt, false).unwrap().count, 0);
    tx.rollback().unwrap();
    fs::write(&extra, "changed independently").unwrap();
    assert!(inspect(&db, "s").unwrap().is_empty());
    assert_eq!(release_originals(&db, "s").unwrap(), None);
    assert_eq!(fs::read_to_string(&extra).unwrap(), "changed independently");
}

#[test]
fn recovery_keeps_different_unreported_files_until_confirmed() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let mut req = acceptance(dir.path());
    fs::create_dir_all(&req.folder).unwrap();
    let same = req.folder.join("same");
    let extra = req.folder.join("extra");
    fs::write(&same, "unchanged").unwrap();
    fs::write(&extra, "original").unwrap();
    req.own_files = vec![same, extra.clone()];
    let db = database();
    backup(&db, &reading(dir.path()).roots, &req, &[]).unwrap();
    fs::write(&extra, "updated").unwrap();
    recover(&db, "s").unwrap();
    assert_eq!(Record::list(&db, "s").unwrap().len(), 1);
    let changes = inspect(&db, "s").unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].path, "extra");
    assert!(matches!(&changes[0].undo, UndoState::Conflict { .. }));
    let seed = RandomState::new();
    let seen = undo(&db, "s", Conflicts::Ask, &seed).unwrap().unwrap().seen;
    assert_eq!(fs::read(&extra).unwrap(), b"updated");
    assert!(
        undo(&db, "s", Conflicts::Restore { seen }, &seed)
            .unwrap()
            .is_none()
    );
    assert_eq!(fs::read(&extra).unwrap(), b"original");
}

#[test]
fn resuming_a_partial_undo_leaves_a_recreated_file_alone() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let request = acceptance(dir.path());
    let nested = request.folder.join("sub");
    fs::create_dir_all(&nested).unwrap();
    let a = request.folder.join("a");
    let b = nested.join("b");
    fs::write(&b, "second original").unwrap();
    let db = database();
    let attempt = backup(&db, &roots, &request, &[plan("a"), plan("sub/b")]).unwrap();
    fs::write(&a, "generated").unwrap();
    fs::remove_file(&b).unwrap();
    fs::remove_dir(&nested).unwrap();
    assert_eq!(finish(&db, "s", &attempt, false).unwrap().count, 2);
    let seed = RandomState::new();
    assert!(matches!(undo(&db, "s", Conflicts::Ask, &seed),
        Err(ReviewError::CannotUndo { path, .. }) if path == "sub/b"));
    assert!(!a.exists());
    fs::create_dir(&nested).unwrap();
    fs::write(&a, "generated").unwrap();
    let blocked = undo(&db, "s", Conflicts::Ask, &seed).unwrap();
    assert_eq!(
        fs::read_to_string(&a).ok().as_deref(),
        Some("generated"),
        "{blocked:?}"
    );
    let pending = blocked.unwrap();
    assert_eq!(pending.files.len(), 1);
    assert_eq!(pending.files[0].path, "sub/b");
    assert!(
        undo(&db, "s", Conflicts::Restore { seen: pending.seen }, &seed)
            .unwrap()
            .is_none()
    );
    assert_eq!(fs::read_to_string(&b).unwrap(), "second original");
}

#[test]
fn a_stale_decision_after_the_conflict_disappears_completes_the_merge() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let req = acceptance(dir.path());
    fs::create_dir_all(&req.folder).unwrap();
    let file = req.folder.join("rule");
    let seed = RandomState::new();
    let db = database();
    for restore in [true, false] {
        fs::write(&file, "original\nuntouched\nend").unwrap();
        let attempt = backup(&db, &reading(dir.path()).roots, &req, &[plan("rule")]).unwrap();
        fs::write(&file, "applied\nuntouched\nend").unwrap();
        finish(&db, "s", &attempt, false).unwrap();
        fs::write(&file, "conflicting\nuntouched\nend").unwrap();
        let seen = undo(&db, "s", Conflicts::Ask, &seed).unwrap().unwrap().seen;
        fs::write(&file, "applied\nuntouched\nlater").unwrap();
        let choice = if restore {
            Conflicts::Restore { seen }
        } else {
            Conflicts::Keep { seen }
        };
        assert!(undo(&db, "s", choice, &seed).unwrap().is_none());
        assert_eq!(fs::read(&file).unwrap(), b"original\nuntouched\nlater");
    }
}

#[test]
fn deleted_rules_match_case_variants_during_registration_and_reconciliation() {
    for saved in [true, false] {
        let _scope = scope();
        let dir = tempfile::tempdir().unwrap();
        let roots = reading(dir.path()).roots;
        let mut input = acceptance(dir.path());
        fs::create_dir(&input.folder).unwrap();
        let rule = input.folder.join("AGENTS.override.md");
        fs::write(&rule, "original").unwrap();
        input.own_files = vec![rule.clone()];
        let db = database();
        let mut attempt = backup(&db, &roots, &input, &[]).unwrap();
        fs::remove_file(&rule).unwrap();
        let name = Path::new("agents.override.md");
        if saved {
            edited(&db, &roots, &input, name).unwrap();
        }
        attempt.reported.insert(name.to_owned(), saved);
        attempt.reconcile(&db, &roots, &input).unwrap();
        assert_eq!(finish(&db, "s", &attempt, false).unwrap().count, 1);
        let files = inspect(&db, "s").unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].undo, UndoState::Ready);
        undo(&db, "s", Conflicts::Ask, &RandomState::new()).unwrap();
        assert_eq!(fs::read(&rule).unwrap(), b"original");
    }
}

#[test]
fn backup_keeps_distinct_files_and_merges_aliases_on_the_current_volume() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let mut input = acceptance(dir.path());
    fs::create_dir(&input.folder).unwrap();
    let upper = input.folder.join("RULE.md");
    let lower = input.folder.join("rule.md");
    fs::write(&upper, "upper").unwrap();
    let aliases = lower.exists();
    if !aliases {
        fs::write(&lower, "lower").unwrap();
    }
    input.own_files = vec![upper.clone(), lower.clone()];
    let db = database();
    let attempt = backup(&db, &roots, &input, &[]).unwrap();
    assert_eq!(
        Record::list(&db, "s").unwrap().len(),
        if aliases { 1 } else { 2 }
    );
    fs::write(&lower, "edit").unwrap();
    edited(&db, &roots, &input, &lower).unwrap();
    assert_eq!(finish(&db, "s", &attempt, false).unwrap().count, 1);
    undo(&db, "s", Conflicts::Ask, &RandomState::new()).unwrap();
    assert_eq!(fs::read(&upper).unwrap(), b"upper");
    assert_eq!(
        fs::read_to_string(&lower).unwrap(),
        if aliases { "upper" } else { "lower" }
    );
}

#[test]
fn undoing_new_files_removes_only_the_empty_folders_created_with_them() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let request = acceptance(dir.path());
    let project = &request.folder;
    fs::create_dir_all(project.join("existing")).unwrap();
    let plans = [
        "existing/rule.md",
        ".github/workflows/tests.yml",
        ".github/workflows/lint.yml",
        "kept/rule.md",
        "gone/rule.md",
        "gone/inner/rule.md",
    ];
    let db = database();
    let attempt = backup(&db, &roots, &request, &plans.map(plan)).unwrap();
    for file in plans {
        let file = project.join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "new\n").unwrap();
    }
    finish(&db, "s", &attempt, false).unwrap();
    fs::write(project.join("kept/mine.md"), "mine\n").unwrap();
    fs::remove_file(project.join("gone/rule.md")).unwrap();
    fs::remove_dir_all(project.join("gone/inner")).unwrap();

    assert!(
        undo(&db, "s", Conflicts::Ask, &RandomState::new())
            .unwrap()
            .is_none()
    );
    let mut left: Vec<_> = fs::read_dir(project)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    left.sort();
    assert_eq!(left, ["existing", "kept"]);
    assert_eq!(fs::read_dir(project.join("existing")).unwrap().count(), 0);
    assert_eq!(
        fs::read_to_string(project.join("kept/mine.md")).unwrap(),
        "mine\n"
    );
}

fn added_rule() -> (tempfile::TempDir, Connection, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let request = acceptance(dir.path());
    fs::create_dir(&request.folder).unwrap();
    let db = database();
    let attempt = backup(&db, &roots, &request, &[plan("rules/guide.md")]).unwrap();
    let rules = request.folder.join("rules");
    fs::create_dir(&rules).unwrap();
    fs::write(rules.join("guide.md"), "new").unwrap();
    finish(&db, "s", &attempt, false).unwrap();
    (dir, db, rules)
}

#[test]
fn undo_preserves_a_different_directory_at_the_same_path() {
    let _scope = scope();
    let (_dir, db, rules) = added_rule();
    fs::rename(&rules, rules.with_file_name("archived")).unwrap();
    fs::create_dir(&rules).unwrap();
    assert!(
        undo(&db, "s", Conflicts::Ask, &RandomState::new())
            .unwrap()
            .is_none()
    );
    assert!(
        rules.is_dir(),
        "undo removed the new empty directory at the same path"
    );
}

#[test]
fn undo_succeeds_when_permissions_prevent_removing_an_empty_folder() {
    let _scope = scope();
    let (_dir, db, rules) = added_rule();
    let parent = rules.parent().unwrap();
    fs::set_permissions(parent, fs::Permissions::from_mode(0o555)).unwrap();
    let result = undo(&db, "s", Conflicts::Ask, &RandomState::new());
    fs::set_permissions(parent, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!rules.join("guide.md").exists());
    assert!(rules.is_dir());
    assert!(result.unwrap().is_none());
    assert!(Record::list(&db, "s").unwrap().is_empty());
}

#[test]
fn recovery_finishes_the_interrupted_folder_cleanup() {
    let _scope = scope();
    let (_dir, db, rules) = added_rule();
    let Undo::Ready(_) = prepare_undo(&db, "s", Conflicts::Ask, &RandomState::new()).unwrap()
    else {
        panic!("undo should be allowed");
    };
    fs::remove_file(rules.join("guide.md")).unwrap();
    let pending = recover(&db, "s").unwrap();
    assert!(pending.is_none());
    assert!(!rules.exists());
    assert!(Record::list(&db, "s").unwrap().is_empty());
}

#[test]
fn undo_keeps_the_files_behind_a_replacement_link() {
    let _scope = scope();
    let (_dir, db, rules) = added_rule();
    let moved = rules.with_file_name("moved");
    fs::rename(&rules, &moved).unwrap();
    symlink(&moved, &rules).unwrap();
    assert!(matches!(
        undo(&db, "s", Conflicts::Ask, &RandomState::new()),
        Err(ReviewError::CannotUndo { .. })
    ));
    assert!(rules.is_symlink());
    assert_eq!(fs::read_to_string(moved.join("guide.md")).unwrap(), "new");
    assert_eq!(Record::list(&db, "s").unwrap().len(), 1);
}

#[test]
fn undo_leaves_folders_without_a_recorded_identity() {
    let _scope = scope();
    let (_dir, db, rules) = added_rule();
    db.execute("UPDATE changes SET folders=NULL", []).unwrap();
    assert!(
        undo(&db, "s", Conflicts::Ask, &RandomState::new())
            .unwrap()
            .is_none()
    );
    assert!(rules.is_dir());
    assert!(!rules.join("guide.md").exists());
}

#[test]
fn version_two_keeps_each_folder_identity() {
    let sample: serde_json::Value = serde_json::from_str(include_str!("fixtures/v2.json")).unwrap();
    let folders: Vec<files::Folder> = serde_json::from_value(sample["folders"].clone()).unwrap();
    assert_eq!(serde_json::to_value(folders).unwrap(), sample["folders"]);
}

#[test]
fn undo_rejects_a_reported_change_without_any_backup() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let request = acceptance(dir.path());
    fs::create_dir(&request.folder).unwrap();
    let db = database();
    let attempt = backup(&db, &roots, &request, &[plan("rule")]).unwrap();
    fs::write(request.folder.join("extra"), "new").unwrap();
    edited(&db, &roots, &request, Path::new("extra")).unwrap();
    finish(&db, "s", &attempt, false).unwrap();
    assert!(matches!(
        undo(&db, "s", Conflicts::Ask, &RandomState::new()),
        Err(ReviewError::Unknown)
    ));
}

#[test]
fn retry_and_normal_completion_skip_the_contents_of_unused_backups() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let mut request = acceptance(dir.path());
    fs::create_dir(&request.folder).unwrap();
    let spare = request.folder.join("spare");
    fs::write(&spare, "mine").unwrap();
    request.own_files.push(spare);
    let db = database();
    let attempt = backup(&db, &roots, &request, &[plan("rule")]).unwrap();
    assert_eq!(
        db.execute("UPDATE changes SET before_mode=NULL WHERE planned=0", [])
            .unwrap(),
        1
    );
    assert!(matches!(
        Record::list(&db, "s"),
        Err(ReviewError::DatabaseDamaged)
    ));
    retry(&db, "s").unwrap();
    fs::write(request.folder.join("rule"), "new").unwrap();
    assert_eq!(finish(&db, "s", &attempt, false).unwrap().count, 1);
    assert_eq!(Record::list(&db, "s").unwrap().len(), 1);
}
