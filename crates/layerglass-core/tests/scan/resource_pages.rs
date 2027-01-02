//! Uses temporary files to test the resource tree, reading in chunks, and the visibility of local
//! credentials.
#![allow(clippy::disallowed_methods)]

use crate::fixtures::Fixture;
use layerglass_core::model::{Detail, DiagnosticState, DirectoryRowKind, FileState, KindId};
use layerglass_core::{Error, scan};
use std::path::Path;

#[test]
fn a_resource_directory_can_show_hidden_dependencies_aliases_and_cycles() {
    let f = Fixture::new();
    let root = ".claude/skills/demo";
    f.home(&format!("{root}/SKILL.md"), "# Demo");
    f.home(&format!("{root}/node_modules/p/.info"), "ready\n");
    f.link(
        &f.path(&format!("{root}/node_modules")),
        &format!("{root}/alias"),
    );
    f.link(&f.path(root), &format!("{root}/node_modules/p/again"));
    f.link(Path::new("self-link"), &format!("{root}/self-link"));
    let outside = f.home("unrelated/file.txt", "private");
    f.link(&outside, &format!("{root}/outside.txt"));
    let s = scan(&f.roots);
    let skill = s.report().tools[0].setups[0]
        .kinds
        .iter()
        .find(|k| k.id == KindId::Skills)
        .unwrap()
        .items
        .first()
        .unwrap();
    let Detail::Skill(entry) = &skill.detail else {
        panic!("Skill")
    };
    let id = &entry.folder.as_ref().unwrap().id;
    let children = s.directory_page(id, 0).unwrap();
    let lookup = |name: &str| children.rows.iter().find(|r| r.name == name).unwrap();
    assert_eq!(lookup("outside.txt").kind, DirectoryRowKind::Outside);
    assert_eq!(lookup("self-link").kind, DirectoryRowKind::Cycle);
    assert!(s.file_page(&lookup("outside.txt").id, 0, true).is_err());
    for name in ["node_modules", "alias"] {
        let first = s.directory_page(&lookup(name).id, 0).unwrap();
        let package = first.rows.iter().find(|r| r.name == "p").unwrap();
        let nested = s.directory_page(&package.id, 0).unwrap();
        assert_eq!(
            nested.rows.iter().find(|r| r.name == "again").unwrap().kind,
            DirectoryRowKind::Cycle
        );
        let hidden = nested.rows.iter().find(|r| r.name == ".info").unwrap();
        if let Some(file) = &hidden.report_file {
            assert_eq!(s.read_file(file).unwrap().text, "ready");
        } else {
            assert_eq!(s.file_page(&hidden.id, 0, false).unwrap().text, "ready\n");
        }
    }
    assert!(
        s.directory_page(&f.path("unrelated").to_string_lossy(), 0)
            .is_err()
    );
    f.home(&format!("{root}/new.txt"), "new");
    assert!(matches!(
        s.directory_page(id, 0),
        Err(Error::FileChanged { .. })
    ));
}

#[test]
fn a_plist_opened_as_an_ordinary_file_still_masks_its_values() {
    let f = Fixture::new();
    // Make the body long enough to fill a separate first page.
    let xml = format!(
        "<plist><dict>\n<key>theme</key><string>darkTheme</string>\n<key>apiKey</key>\n<string>privateNeedle</string>\n<key>note</key><string>{}</string>\n</dict></plist>\n",
        "filler ".repeat(4096)
    );
    f.home(".claude/CLAUDE.md", "@imported.plist\n");
    f.home(".claude/imported.plist", &xml);
    f.home(".claude/skills/demo/SKILL.md", "# Demo");
    f.home(".claude/skills/demo/assets/member.plist", &xml);
    let s = scan(&f.roots);
    let setup = &s.report().tools[0].setups[0];
    let skills = setup.kinds.iter().find(|k| k.id == KindId::Skills).unwrap();
    let Detail::Skill(skill) = &skills.items[0].detail else {
        panic!("Skill")
    };
    let top = s
        .directory_page(&skill.folder.as_ref().unwrap().id, 0)
        .unwrap();
    let assets = top.rows.iter().find(|r| r.name == "assets").unwrap();
    let member = &s.directory_page(&assets.id, 0).unwrap().rows[0];
    let imported = s
        .report()
        .files
        .iter()
        .find(|file| file.path.ends_with("imported.plist"))
        .unwrap();
    let texts = [
        s.read_file(&imported.id).unwrap().text,
        s.file_preview(&imported.id).unwrap().expect("first screen"),
        match &member.report_file {
            Some(file) => s.read_file(file).unwrap().text,
            None => s.file_page(&member.id, 0, false).unwrap().text,
        },
    ];
    for text in texts {
        assert!(text.contains("darkTheme") && !text.contains("privateNeedle"));
    }
    let search = |word: &str| {
        s.search_text_until(
            std::slice::from_ref(&setup.id),
            &[word.to_owned()],
            None,
            || false,
        )
        .hits
    };
    assert!(!search("darkTheme").is_empty());
    assert!(search("privateNeedle").is_empty());
}

#[test]
fn a_members_place_survives_changes_and_tells_equally_masked_names_apart() {
    let f = Fixture::new();
    let root = ".claude/skills/demo";
    f.home(&format!("{root}/SKILL.md"), "# Demo");
    let folder = |letter: &str| format!("{root}/ghp_{}", letter.repeat(36));
    f.home(&format!("{}/one.txt", folder("A")), "one");
    f.home(&format!("{}/two.txt", folder("B")), "two");
    let read = || {
        let s = scan(&f.roots);
        let kinds = &s.report().tools[0].setups[0].kinds;
        let skills = kinds.iter().find(|k| k.id == KindId::Skills).unwrap();
        let Detail::Skill(skill) = &skills.items[0].detail else {
            panic!("Skill")
        };
        let mut rows = s
            .directory_page(&skill.folder.as_ref().unwrap().id, 0)
            .unwrap()
            .rows;
        rows.retain(|row| row.kind == DirectoryRowKind::Folder);
        rows
    };
    let before = read();
    assert_eq!(before.len(), 2);
    assert_eq!(before[0].name, before[1].name);
    assert_ne!(before[0].place, before[1].place);
    std::fs::rename(f.path(&folder("A")), f.path("moved")).unwrap();
    f.home(&format!("{}/three.txt", folder("B")), "three");
    let after = read();
    assert_eq!(after.len(), 1);
    assert_ne!(after[0].id, before[1].id);
    assert_eq!(after[0].place, before[1].place);
}

#[test]
fn large_text_reaches_the_last_utf8_character_and_rejects_a_stale_version() {
    let f = Fixture::new();
    let mut body = "测".repeat(4 * 1024 * 1024 / 3 + 500);
    body.push_str("\nEND验证");
    let path = ".claude/CLAUDE.md";
    f.home(path, &body);
    let s = scan(&f.roots);
    let file = s
        .report()
        .files
        .iter()
        .find(|m| m.name == "CLAUDE.md")
        .unwrap();
    assert_eq!(file.state, FileState::TooLarge);
    let first = s.file_page(&file.id, 0, false).unwrap();
    assert!(first.masked && !first.text.contains('测'));
    assert!(s.file_page(&file.id, first.count, true).is_err());
    let tail = s.file_page(&file.id, first.count - 1, false).unwrap();
    assert!(tail.text.ends_with("END验证"));
    let mut read = String::new();
    for index in 0..first.count {
        let p = s.file_page(&file.id, index, true).unwrap();
        assert!(p.text.len() <= 32 * 1024 + 3);
        read.push_str(&p.text);
    }
    assert_eq!(read, body);
    f.home(path, "replacement");
    assert!(matches!(
        s.file_page(&file.id, 0, true),
        Err(Error::FileChanged { .. })
    ));
}

#[test]
fn equal_length_rewrites_invalidate_private_and_large_pages_and_change_the_report() {
    for (path, size) in [
        (".claude/.credentials.json", 12),
        (".claude/CLAUDE.md", 4 * 1024 * 1024 + 1),
    ] {
        let f = Fixture::new();
        f.home(".claude/settings.json", "{}");
        let file = f.home(path, &"a".repeat(size));
        let before = scan(&f.roots);
        let old = before
            .report()
            .files
            .iter()
            .find(|m| m.path.ends_with(path))
            .unwrap();
        assert!(
            before
                .file_page(&old.id, 0, true)
                .unwrap()
                .text
                .starts_with('a')
        );
        f.home(path, &"b".repeat(size));
        std::fs::File::open(file)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH)
            .unwrap();
        assert!(matches!(
            before.file_page(&old.id, 0, true),
            Err(Error::FileChanged { .. })
        ));
        let after = scan(&f.roots);
        let new = after
            .report()
            .files
            .iter()
            .find(|m| m.id == old.id)
            .unwrap();
        assert_ne!(new.revision, old.revision);
        assert_ne!(before.report(), after.report());
        assert!(after.file_page(&new.id, 0, false).unwrap().masked);
        assert!(
            after
                .file_page(&new.id, 0, true)
                .unwrap()
                .text
                .starts_with('b')
        );
    }
}

#[test]
fn only_the_native_credential_file_itself_can_be_revealed() {
    let f = Fixture::new();
    f.home(".codex/config.toml", "");
    let auth = f.home(".codex/auth.json", r#"{"token":"fake-user-only"}"#);
    f.home(".claude/settings.json", "{}");
    f.home(
        ".claude/.credentials.json",
        r#"{"unknown":"fake-private-field"}"#,
    );
    let s = scan(&f.roots);
    for name in ["auth.json", ".credentials.json"] {
        let meta = s.report().files.iter().find(|m| m.name == name).unwrap();
        assert_eq!(meta.state, FileState::PrivateText);
        assert!(s.file_page(&meta.id, 0, false).unwrap().masked);
        assert!(
            s.file_page(&meta.id, 0, true)
                .unwrap()
                .text
                .contains("fake-")
        );
        assert!(!format!("{:?}", s.report()).contains("fake-"));
    }
    let meta = s
        .report()
        .files
        .iter()
        .find(|m| m.name == "auth.json")
        .unwrap();
    std::fs::remove_file(auth).unwrap();
    let foreign = f.home("account/credentials", "outside");
    f.link(&foreign, ".codex/auth.json");
    assert!(s.file_page(&meta.id, 0, true).is_err());
    let updated = scan(&f.roots);
    assert!(updated.file_page(&meta.id, 0, true).is_err());
}

#[test]
fn an_offline_rule_directory_marks_its_scope_unchecked_then_recovers() {
    let f = Fixture::new();
    f.home(".claude/settings.json", "{}");
    f.home(".claude/rules/local.md", "# Available");
    let link = f.link(
        Path::new("/net/layerglass-test/offline"),
        ".claude/rules/team",
    );
    let s = scan(&f.roots);
    let file = s
        .report()
        .files
        .iter()
        .find(|m| m.path.ends_with("/rules/team"))
        .unwrap();
    assert_eq!(file.state, FileState::UncheckedDirectory);
    let health = layerglass_core::rules::setup_diagnostics(s.report(), &[]);
    assert!(
        health
            .iter()
            .flat_map(|h| &h.diagnostics)
            .any(|d| d.source.file == file.id
                && d.state == DiagnosticState::Unknown
                && d.kind == KindId::ClaudeMd)
    );
    std::fs::remove_file(link).unwrap();
    f.home(".claude/rules/team/a.md", "# Restored");
    let updated = scan(&f.roots);
    assert!(
        updated
            .report()
            .files
            .iter()
            .any(|m| m.path.ends_with("/team/a.md"))
    );
    assert!(
        layerglass_core::rules::setup_diagnostics(updated.report(), &[])
            .iter()
            .flat_map(|h| &h.diagnostics)
            .all(|d| d.source.file != file.id)
    );
}

#[test]
fn the_short_preview_uses_whole_document_secret_ranges_even_at_the_screen_boundary() {
    let f = Fixture::new();
    let secret = "fake_private_value".repeat(900);
    let json = format!(
        r#"{{"label":"public","padding":"{}","access_token":"{secret}","other":"{}"}}"#,
        "a".repeat(3990),
        "b".repeat(9000)
    );
    f.home(".claude/settings.json", &json);
    let s = scan(&f.roots);
    let file = s
        .report()
        .files
        .iter()
        .find(|file| file.name == "settings.json")
        .unwrap();
    let preview = s.file_preview(&file.id).unwrap().unwrap();
    assert!(preview.contains("public") && preview.contains("••••"));
    assert!(preview.len() <= 4096 && !preview.contains("fake_private"));
    let path = f.home(".claude/settings.json", &json);
    std::fs::File::open(path)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();
    assert_eq!(s.file_preview(&file.id).unwrap(), Some(preview));
    assert!(!s.read_file(&file.id).unwrap().text.contains("fake_private"));
    f.home(".claude/settings.json", "{}");
    assert!(matches!(
        s.file_preview(&file.id),
        Err(Error::FileChanged { .. })
    ));
}

#[test]
fn selected_resource_reopens_in_a_new_scan_only_under_a_still_registered_component() {
    let f = Fixture::new();
    let root = ".claude/skills/demo";
    f.home(&format!("{root}/SKILL.md"), "# Demo");
    let leaf = format!("{root}/node_modules/.readme");
    f.home(&leaf, "original");
    let old = scan(&f.roots);
    let skill = old.report().tools[0].setups[0]
        .kinds
        .iter()
        .find(|k| k.id == KindId::Skills)
        .unwrap()
        .items
        .first()
        .unwrap();
    let Detail::Skill(entry) = &skill.detail else {
        panic!("skill")
    };
    let root_id = &entry.folder.as_ref().unwrap().id;
    let dep = old
        .directory_page(root_id, 0)
        .unwrap()
        .rows
        .into_iter()
        .find(|r| r.name == "node_modules")
        .unwrap();
    let row = old.directory_page(&dep.id, 0).unwrap().rows.remove(0);
    assert!(row.report_file.is_none());
    assert!(old.resource_reference(&dep.id, &row.id).is_err());
    let file = old.resource_reference(root_id, &row.id).unwrap();
    let next = scan(&f.roots);
    assert!(next.file_page(&row.id, 0, false).is_err());
    assert_eq!(
        next.resource_page(&file, 0, false).unwrap().text,
        "original"
    );
    f.home(&leaf, "fresh");
    assert!(next.resource_page(&file, 0, true).is_err());
    assert_eq!(
        scan(&f.roots).resource_page(&file, 0, false).unwrap().text,
        "fresh"
    );
    std::fs::remove_file(f.path(&leaf)).unwrap();
    let outside = f.home("elsewhere.txt", "outside");
    f.link(&outside, &leaf);
    assert!(scan(&f.roots).resource_page(&file, 0, true).is_err());
    std::fs::rename(f.path(root), f.path("retired")).unwrap();
    assert!(matches!(
        scan(&f.roots).resource_page(&file, 0, true),
        Err(Error::UnknownFile(_))
    ));
    let _restricted = layerglass_core::ReadScope::new(None);
    assert!(matches!(
        old.directory_page(root_id, 0),
        Err(Error::DirectoryUnavailable { .. })
    ));
}

#[test]
fn plain_lines_that_exactly_fill_a_large_file_page_stay_visible() {
    let f = Fixture::new();
    let line = "x".repeat(32767) + "\n";
    f.home(".claude/CLAUDE.md", &line.repeat(129));
    let s = scan(&f.roots);
    let file = s
        .report()
        .files
        .iter()
        .find(|file| file.name == "CLAUDE.md")
        .unwrap();
    for index in [0, 1, 128] {
        let page = s.file_page(&file.id, index, false).unwrap();
        assert!(!page.masked);
        assert_eq!(page.text, line);
    }
}

fn check_masked_settings(body: &str, needle: &str) {
    let f = Fixture::new();
    f.home(
        ".claude/settings.json",
        &format!("{body}{}", " ".repeat(17000)),
    );
    let s = scan(&f.roots);
    let ids = [s.report().tools[0].setups[0].id.clone()];
    let m = s
        .report()
        .files
        .iter()
        .find(|m| m.name == "settings.json")
        .unwrap();
    assert!(m.error.is_none());
    assert_eq!(
        [
            serde_json::to_string(s.report()).unwrap().contains(needle),
            s.read_file(&m.id).unwrap().text.contains(needle),
            s.file_preview(&m.id).unwrap().unwrap().contains(needle),
            !s.search_text_until(&ids, &[needle.into()], None, || false)
                .hits
                .is_empty()
        ],
        [false; 4],
        "{body}"
    );
}

#[test]
fn nested_values_cannot_inherit_secret_exceptions() {
    for (body, needle) in [
        (
            r#"{"bearer_token_env_var":{"pass\u0077ord":"PRIVATE_123_VALUE"}}"#,
            "PRIVATE_123_VALUE",
        ),
        (
            r#"{"bearer_token_env_var":["PRIVATE_123_VALUE"]}"#,
            "PRIVATE_123_VALUE",
        ),
        (
            r#"{"auth":{"secret":{"type":"internalmarker"}}}"#,
            "internalmarker",
        ),
        (r#"{"tokens":{"pass\u0077ord":12345}}"#, "12345"),
    ] {
        check_masked_settings(body, needle);
    }
}

#[test]
fn connection_siblings_remain_private() {
    for member in [r#""command":"node""#, r#""url":"https://x.invalid""#] {
        check_masked_settings(
            &format!(r#"{{"credentials":{{{member},"value":"plainmarker"}}}}"#),
            "plainmarker",
        );
    }
}

#[test]
fn encoded_query_names_and_addresses_in_variables_are_masked() {
    for (body, needle) in [
        (
            r#"{"env":{"ANTHROPIC_BASE_URL":"https://x.invalid/?sig=fixturemarker"}}"#,
            "fixturemarker",
        ),
        (
            r#"{"url":"https://x.invalid/?api%5Fkey=signedMarker"}"#,
            "signedMarker",
        ),
        (
            r#"{"env":{"ADDRESS":"https://u:passwdmarker@x.invalid/"}}"#,
            "passwdmarker",
        ),
    ] {
        check_masked_settings(body, needle);
    }
}

fn resource_root(s: &layerglass_core::Scan) -> String {
    s.report()
        .tools
        .iter()
        .flat_map(|t| &t.setups)
        .flat_map(|s| &s.kinds)
        .flat_map(|k| &k.items)
        .find_map(|i| match &i.detail {
            Detail::Declaration(d) => d.contents.as_ref(),
            Detail::Skill(d) => d.folder.as_ref(),
            _ => None,
        })
        .unwrap()
        .id
        .clone()
}

#[test]
fn restoring_a_member_requires_the_original_directory_version() {
    let f = Fixture::new();
    let root = ".openclaw/skills/demo";
    f.home(
        &format!("{root}/SKILL.md"),
        "---\nname: demo\ndescription: example\n---\n",
    );
    f.home(&format!("{root}/readme.txt"), "original");
    let s = scan(&f.roots);
    let dir = resource_root(&s);
    let row = s
        .directory_page(&dir, 0)
        .unwrap()
        .rows
        .into_iter()
        .find(|r| r.name == "readme.txt")
        .unwrap();
    let file = s.resource_reference(&dir, &row.id).unwrap();
    let other = scan(&f.roots);
    std::fs::rename(f.path(root), f.path("retired")).unwrap();
    f.home(&format!("{root}/readme.txt"), "replacement");
    assert!(other.directory_page(&dir, 0).is_err());
    assert!(matches!(
        other.resource_page(&file, 0, false),
        Err(Error::FileChanged { .. })
    ));
}

#[test]
fn private_resource_subfolders_are_names_only_in_previews_and_pages() {
    for root in [".claude/skills/demo", ".openclaw/skills/demo"] {
        let f = Fixture::new();
        f.home(
            &format!("{root}/SKILL.md"),
            "---\nname: demo\ndescription: example\n---\n",
        );
        for sub in ["sessions", "memory", "credentials"] {
            f.home(&format!("{root}/{sub}/notes.txt"), "privatemarker");
        }
        f.link(
            &f.path(&format!("{root}/memory/notes.txt")),
            &format!("{root}/alias.txt"),
        );
        let s = scan(&f.roots);
        let id = resource_root(&s);
        let page = s.directory_page(&id, 0).unwrap();
        for name in ["sessions", "memory", "credentials", "alias.txt"] {
            let row = page.rows.iter().find(|r| r.name == name).unwrap();
            assert_eq!(row.kind, DirectoryRowKind::Unavailable, "{root}/{name}");
            assert!(s.directory_page(&row.id, 0).is_err());
        }
        let ids = s
            .report()
            .tools
            .iter()
            .flat_map(|t| &t.setups)
            .map(|s| s.id.clone())
            .collect::<Vec<_>>();
        assert!(
            s.search_text_until(&ids, &["privatemarker".into()], None, || false)
                .hits
                .is_empty()
        );
        assert!(
            !s.report()
                .files
                .iter()
                .any(|m| m.name == "notes.txt" || m.name == "alias.txt")
        );
    }
}

#[test]
fn a_private_name_as_the_skill_root_does_not_hide_its_entry() {
    for (tool, name) in [".claude", ".openclaw"]
        .into_iter()
        .flat_map(|tool| ["memory", "sessions", "credentials"].map(|name| (tool, name)))
    {
        let f = Fixture::new();
        let root = format!("{tool}/skills/{name}");
        let body = format!("---\nname: {name}\ndescription: example\n---\n# Demo");
        f.home(&format!("{root}/SKILL.md"), &body);
        let s = scan(&f.roots);
        let file = s
            .report()
            .files
            .iter()
            .find(|m| m.name == "SKILL.md")
            .unwrap();
        assert_eq!(s.read_file(&file.id).unwrap().text, body);
    }
}

#[test]
fn blocked_credential_files_and_aliases_never_take_a_page_slot() {
    let f = Fixture::new();
    let root = ".claude/skills/demo";
    f.home(&format!("{root}/SKILL.md"), "# Demo");
    let private = f.home(&format!("{root}/.env"), "hidden");
    f.link(&private, &format!("{root}/alias.txt"));
    for n in 0..80 {
        f.home(&format!("{root}/x{n:02}.txt"), "entry");
    }
    let s = scan(&f.roots);
    let id = resource_root(&s);
    let first = s.directory_page(&id, 0).unwrap();
    assert_eq!(first.rows.len(), 80);
    assert_eq!(first.rows.last().unwrap().name, "x78.txt");
    let next = s.directory_page(&id, first.next.unwrap()).unwrap();
    assert_eq!(next.rows.len(), 1);
    assert_eq!(next.rows[0].name, "x79.txt");
    assert!(next.next.is_none());
}

#[test]
fn a_skill_below_an_unrelated_memory_folder_can_be_read() {
    let f = Fixture::new();
    f.home("memory/demo/SKILL.md", "# Demo");
    f.home("memory/demo/readme.txt", "visible");
    f.link(&f.path("memory/demo"), ".claude/skills/demo");
    let s = scan(&f.roots);
    let page = s.directory_page(&resource_root(&s), 0).unwrap();
    assert!(
        page.rows
            .iter()
            .any(|row| row.name == "readme.txt" && row.kind != DirectoryRowKind::Unavailable)
    );
}

#[test]
fn registered_credential_files_and_aliases_are_omitted() {
    let f = Fixture::new();
    let root = ".openclaw/skills/demo";
    f.home(
        &format!("{root}/SKILL.md"),
        "---\nname: demo\ndescription: example\n---\n",
    );
    for name in ["credentials.json", "auth-profiles.json", "secrets.json"] {
        let private = f.home(&format!("{root}/{name}"), "hidden");
        f.link(&private, &format!("{root}/alias-{name}.txt"));
    }
    let s = scan(&f.roots);
    let page = s.directory_page(&resource_root(&s), 0).unwrap();
    assert_eq!(
        page.rows
            .iter()
            .map(|row| row.name.as_str())
            .collect::<Vec<_>>(),
        ["SKILL.md"]
    );
}
