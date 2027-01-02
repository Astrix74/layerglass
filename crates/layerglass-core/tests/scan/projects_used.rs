//! Checks which directories each tool has used, when it last used them, and their trust status.
//! Evaluates trust records separately from evidence of project use.
#![allow(clippy::disallowed_methods)] // Writes fixtures only in temporary directories.

use std::path::Path;

use crate::fixtures::Fixture;
use crate::project_history::{transcripts_of, write_at};
use layerglass_core::model::{Project, ToolId};
use layerglass_core::rules::project_rows;
use layerglass_core::{Scan, scan};

fn projects(s: &Scan, tool: ToolId) -> &[Project] {
    &s.report()
        .tools
        .iter()
        .find(|t| t.id == tool)
        .expect("tool")
        .setups[0]
        .projects
}

fn named<'a>(list: &'a [Project], name: &str) -> &'a Project {
    list.iter()
        .find(|p| p.name == name)
        .unwrap_or_else(|| panic!("no project named {name}"))
}

#[test]
fn a_claude_code_project_counts_as_used_once_it_has_a_session_and_was_last_used_at_its_newest_transcript()
 {
    let f = Fixture::new();
    let used = f.path("work/used");
    let trusted_only = f.path("work/trusted");
    std::fs::create_dir_all(&used).expect("dir");
    std::fs::create_dir_all(&trusted_only).expect("dir");
    f.home(
        ".claude.json",
        &format!(
            r#"{{ "projects": {{
              "{}": {{ "hasTrustDialogAccepted": true, "lastSessionId": "s2" }},
              "{}": {{ "hasTrustDialogAccepted": true }},
              "/": {{ "lastSessionId": "s0" }}
            }} }}"#,
            used.display(),
            trusted_only.display()
        ),
    );
    let transcripts = transcripts_of(&f, &used);
    write_at(&transcripts.join("s1.jsonl"), "{}\n", 1_700_000_000);
    write_at(&transcripts.join("s2.jsonl"), "{}\n", 1_800_000_000);
    // Subagent sessions live one directory deeper and can't establish project use on their own.
    write_at(
        &transcripts.join("s2/subagents/a.jsonl"),
        "{}\n",
        1_900_000_000,
    );
    let s = scan(&f.roots);
    let list = projects(&s, ToolId::ClaudeCode);
    // Root directories above the home folder shouldn't appear as projects.
    let names: Vec<&str> = list.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["used", "trusted"]);
    let used = named(list, "used");
    assert!(used.used);
    assert_eq!(used.last_used, Some(1_800_000_000));
    assert_eq!(used.trust, Some(true));
    let trusted_only = named(list, "trusted");
    assert!(!trusted_only.used);
    assert_eq!(trusted_only.last_used, None);
    assert_eq!(trusted_only.trust, Some(true));
}

/// Builds one Codex session record line with `cwd` as the directory where the session opened.
fn session_meta(cwd: &Path) -> String {
    format!(
        "{{\"timestamp\":\"2026-11-01T10:00:00Z\",\"type\":\"session_meta\",\"payload\":{{\"id\":\"x\",\"cwd\":\"{}\",\"base_instructions\":{{\"text\":\"...\"}}}}}}\n{{\"type\":\"response_item\"}}\n",
        cwd.display()
    )
}

#[test]
fn codex_projects_are_where_it_ran_or_the_app_added_and_trust_is_only_a_status() {
    let f = Fixture::new();
    let ran = f.path("work/app");
    let chat = f.path("work/chat");
    let scratch = f.path("work/scratch");
    let added = f.path("work/added");
    for dir in [&ran, &chat, &scratch, &added] {
        std::fs::create_dir_all(dir).expect("dir");
    }
    f.home(
        ".codex/config.toml",
        &format!(
            "[projects.\"{}\"]\ntrust_level = \"trusted\"\n\n[projects.\"{}\"]\ntrust_level = \"trusted\"\n",
            ran.display(),
            chat.display()
        ),
    );
    let day = f.path(".codex/sessions/2026/11/01");
    write_at(
        &day.join("rollout-2026-11-01T10-00-00-a.jsonl"),
        &session_meta(&ran),
        1_700_000_000,
    );
    write_at(
        &day.join("rollout-2026-11-01T11-00-00-b.jsonl"),
        &session_meta(&ran),
        1_800_000_000,
    );
    write_at(
        &f.path(".codex/sessions/2026/11/02/rollout-2026-11-02T09-00-00-c.jsonl"),
        &session_meta(&scratch),
        1_750_000_000,
    );
    // Starting a chat in the home folder doesn't make it a project.
    write_at(
        &day.join("rollout-2026-11-01T12-00-00-d.jsonl"),
        &session_meta(&f.roots.home),
        1_760_000_000,
    );
    // Only files whose names start with rollout- count as Codex session records here.
    write_at(
        &day.join("other.jsonl"),
        &session_meta(&f.path("work/elsewhere")),
        1_760_000_000,
    );
    f.home(
        ".codex/.codex-global-state.json",
        &format!(
            r#"{{ "local-projects": {{ "p1": {{ "id": "p1", "name": "Added", "rootPaths": ["{}"] }} }} }}"#,
            added.display()
        ),
    );
    let s = scan(&f.roots);
    let list = projects(&s, ToolId::Codex);
    // List explicitly recorded projects first in their original file order. Sort the rest by path.
    let names: Vec<&str> = list.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["app", "chat", "added", "scratch"]);
    let app = named(list, "app");
    assert!(app.used);
    assert_eq!(app.last_used, Some(1_800_000_000));
    assert_eq!(app.trust, Some(true));
    let chat = named(list, "chat");
    assert!(!chat.used);
    assert_eq!(chat.last_used, None);
    assert_eq!(chat.trust, Some(true));
    let scratch = named(list, "scratch");
    assert!(scratch.used);
    assert_eq!(scratch.last_used, Some(1_750_000_000));
    assert_eq!(scratch.trust, None);
    let added = named(list, "added");
    assert!(added.used);
    assert_eq!(added.last_used, None);
    assert_eq!(added.trust, None);
    // Session files and app state identify projects. Keep them out of the list of configuration
    // sources available to open.
    let paths: Vec<&str> = s.report().files.iter().map(|m| m.path.as_str()).collect();
    assert!(!paths.iter().any(|p| p.contains("sessions/")));
    assert!(!paths.iter().any(|p| p.contains(".codex-global-state.json")));
}

#[test]
fn a_moved_codex_project_reappears_as_soon_as_the_new_folder_is_trusted() {
    let f = Fixture::new();
    let original = f.path("work/app");
    let moved = f.path("work/renamed");
    f.home("work/app/AGENTS.md", "# Project instructions\n");
    f.home(
        ".codex/config.toml",
        &format!(
            "[projects.\"{}\"]\ntrust_level = 'trusted'\n[projects.\"{}\"]\ntrust_level = 'trusted'\n",
            original.display(), moved.display()
        ),
    );
    f.home(
        ".codex/sessions/2026/11/01/rollout-2026-11-01T10-00-00-original.jsonl",
        &session_meta(&original),
    );
    let before = scan(&f.roots);
    let previous = project_rows(before.report(), &[]);
    assert_eq!(previous.len(), 1);
    assert_eq!(previous[0].name, "app");

    std::fs::rename(&original, &moved).expect("move fixture project");
    let unrecorded = scan(&f.roots);
    let trusted = project_rows(unrecorded.report(), &[]);
    assert_eq!(trusted.len(), 1);
    assert_eq!(trusted[0].name, "renamed");
    assert!(!trusted[0].tools[0].used);
    let recorded = projects(&unrecorded, ToolId::Codex);
    let old_folder = named(recorded, "app");
    assert!(old_folder.gone && old_folder.used);
    let new_folder = named(recorded, "renamed");
    assert!(!new_folder.gone && !new_folder.used);

    f.home(
        ".codex/sessions/2026/11/01/rollout-2026-11-01T11-00-00-renamed.jsonl",
        &session_meta(&moved),
    );
    let after = scan(&f.roots);
    let current = project_rows(after.report(), &[]);
    assert_eq!(current.len(), 1);
    assert_eq!(current[0].name, "renamed");
    assert_ne!(current[0].id, previous[0].id);
    let files = &after.report().files;
    assert!(
        files
            .iter()
            .any(|file| file.path.ends_with("renamed/AGENTS.md"))
    );
    assert!(
        !files
            .iter()
            .any(|file| file.path.ends_with("app/AGENTS.md"))
    );

    std::fs::remove_dir_all(&moved).expect("remove fixture project");
    let deleted = scan(&f.roots);
    assert!(project_rows(deleted.report(), &[]).is_empty());
    let new_folder = named(projects(&deleted, ToolId::Codex), "renamed");
    assert!(new_folder.gone && new_folder.used);
    assert!(new_folder.settings.is_none());
}

#[test]
fn trust_accepted_at_the_root_still_covers_projects_below_it() {
    let f = Fixture::new();
    // The project is in a non-Git directory and inherits trust from its parent.
    let notes = f.path("notes");
    std::fs::create_dir_all(&notes).expect("dir");
    f.home(
        ".claude.json",
        &format!(
            r#"{{ "projects": {{
              "/": {{ "hasTrustDialogAccepted": true }},
              "{}": {{ "lastSessionId": "s1" }}
            }} }}"#,
            notes.display()
        ),
    );
    let s = scan(&f.roots);
    let list = projects(&s, ToolId::ClaudeCode);
    let names: Vec<&str> = list.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["notes"]);
    assert_eq!(named(list, "notes").trust, Some(true));
}

#[test]
fn a_codex_folder_inside_a_trusted_repository_is_trusted_through_the_repository() {
    let f = Fixture::new();
    let repo = f.path("work/mono");
    let web = repo.join("packages/web");
    f.home("work/mono/.git/HEAD", "ref: refs/heads/main\n");
    std::fs::create_dir_all(&web).expect("dir");
    f.home(
        ".codex/config.toml",
        &format!(
            "[projects.\"{}\"]\ntrust_level = \"trusted\"\n",
            repo.display()
        ),
    );
    f.home(
        "work/mono/packages/web/.codex/config.toml",
        "[mcp_servers.docs]\ncommand = \"docs\"\n",
    );
    write_at(
        &f.path(".codex/sessions/2026/11/01/rollout-2026-11-01T10-00-00-a.jsonl"),
        &session_meta(&web),
        1_800_000_000,
    );
    let s = scan(&f.roots);
    let list = projects(&s, ToolId::Codex);
    let web = named(list, "web");
    assert!(web.used);
    assert_eq!(web.trust, Some(true));
    // Project trust is confirmed, so the project's .codex/ configuration contributes to the
    // effective result.
    assert!(
        web.kinds
            .iter()
            .any(|k| k.id == layerglass_core::model::KindId::CodexMcp)
    );
}

#[test]
fn every_project_is_found_after_over_64_mib_of_unrelated_desktop_state() {
    use std::io::{BufWriter, Write as _};

    let f = Fixture::new();
    let first = f.path("work/added");
    let last = f.path("work/last");
    for path in [&first, &last] {
        std::fs::create_dir_all(path).unwrap();
    }
    f.home(".codex/config.toml", "model = \"gpt\"\n");
    let state = f.path(".codex/.codex-global-state.json");
    let mut writer = BufWriter::new(std::fs::File::create(&state).unwrap());
    writer.write_all(br#"{ "drafts": [ { "body": ""#).unwrap();
    let block = [b'x'; 64 * 1024];
    for _ in 0..1025 {
        writer.write_all(&block).unwrap();
    }
    writer.write_all(br#"" } ], "local-projects":"#).unwrap();
    serde_json::to_writer(
        &mut writer,
        &serde_json::json!({
            "z": { "rootPaths": [false, first, null] },
            "invalid": 3,
            "a": { "rootPaths": [last] },
        }),
    )
    .unwrap();
    writer.write_all(b"}").unwrap();
    writer.flush().unwrap();

    assert!(state.metadata().unwrap().len() > 64 * 1024 * 1024);
    let s = scan(&f.roots);
    let list = projects(&s, ToolId::Codex);
    assert!(named(list, "added").used && named(list, "last").used);
}

#[test]
fn desktop_project_index_does_not_traverse_credential_aliases_or_nonlocal_mounts() {
    use layerglass_core::{LOCAL_VOLUME_FLAG, MountedVolume, ReadScope};
    use std::os::unix::ffi::OsStrExt as _;

    let f = Fixture::new();
    let private = f.path("work/hidden-project");
    std::fs::create_dir_all(&private).unwrap();
    f.home(".codex/config.toml", "model = \"gpt\"\n");
    let json = serde_json::json!({"local-projects":{"p":{"rootPaths":[private]}}}).to_string();
    let credential = f.home("separate/auth.json", &json);
    let entry = f.link(&credential, ".codex/.codex-global-state.json");
    let listed = || {
        let current = scan(&f.roots);
        projects(&current, ToolId::Codex)
            .iter()
            .any(|p| p.name == "hidden-project")
    };
    assert!(!listed());

    std::fs::remove_file(&entry).unwrap();
    let distant = f.home("offline/desktop-state.json", &json);
    f.link(&distant, ".codex/.codex-global-state.json");
    let _scope = ReadScope::new(Some(vec![
        MountedVolume {
            path: b"/".to_vec(),
            flags: LOCAL_VOLUME_FLAG,
        },
        MountedVolume {
            path: f.path("offline").as_os_str().as_bytes().to_vec(),
            flags: 0,
        },
    ]));
    assert!(!listed());
}

#[test]
fn a_leftover_global_file_is_browsable_without_listing_its_projects() {
    let f = Fixture::new();
    let dir = f.path("work/app");
    std::fs::create_dir_all(&dir).expect("dir");
    // Keep only the standalone global configuration file to simulate a system with neither the
    // default .claude directory nor the installed executable.
    f.home(
        ".claude.json",
        &format!(
            r#"{{ "projects": {{ "{}": {{ "hasTrustDialogAccepted": true }} }} }}"#,
            dir.display()
        ),
    );
    let s = scan(&f.roots);
    let claude = s
        .report()
        .tools
        .iter()
        .find(|t| t.id == ToolId::ClaudeCode)
        .expect("tool");
    assert!(claude.available());
    assert_eq!(
        claude.status,
        layerglass_core::model::ToolStatus::GlobalRecordOnly
    );
    assert!(claude.setups[0].files.iter().any(|file| {
        s.report()
            .files
            .iter()
            .any(|meta| meta.id == file.file && meta.name == ".claude.json")
    }));
    assert!(project_rows(s.report(), &[]).is_empty());

    f.home(
        ".claude.json",
        &format!(
            r#"{{"projects":{{"{}":{{"lastSessionId":"fixture"}}}}}}"#,
            dir.display()
        ),
    );
    assert!(project_rows(scan(&f.roots).report(), &[]).is_empty());
}
