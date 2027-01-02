//! The sidebar combines records for the same folder across tools, most recent first. It includes
//! existing folders that were used, explicitly trusted, or selected for preview.
#![allow(clippy::disallowed_methods)] // Writes fixtures only in temporary directories.

use crate::fixtures::Fixture;
use crate::project_history::{transcripts_of, write_at};
use layerglass_core::model::{ProjectRow, ToolId};
use layerglass_core::rules::project_rows;
use layerglass_core::scan;

fn row<'a>(rows: &'a [ProjectRow], name: &str) -> &'a ProjectRow {
    rows.iter()
        .find(|r| r.name == name)
        .unwrap_or_else(|| panic!("no row {name}"))
}

#[test]
fn rows_include_trusted_directories_without_history_and_leave_out_gone_folders() {
    let f = Fixture::new();
    let both = f.path("work/both");
    let undated = f.path("work/undated");
    let trusted = f.path("work/trusted");
    let gone = f.path("work/gone");
    for dir in [&both, &undated, &trusted] {
        std::fs::create_dir_all(dir).expect("dir");
    }
    f.home(
        ".claude.json",
        &format!(
            r#"{{ "projects": {{
              "{}": {{ "hasTrustDialogAccepted": true, "lastSessionId": "a" }},
              "{}": {{ "lastSessionId": "b" }},
              "{}": {{ "hasTrustDialogAccepted": true }},
              "{}": {{ "lastSessionId": "c" }}
            }} }}"#,
            both.display(),
            undated.display(),
            trusted.display(),
            gone.display()
        ),
    );
    write_at(&transcripts_of(&f, &both).join("a.jsonl"), "{}\n", 100);
    // Have Codex use the same directory at a later time.
    f.home(
        ".codex/config.toml",
        &format!(
            "[projects.\"{}\"]\ntrust_level = \"trusted\"\n",
            both.display()
        ),
    );
    write_at(
        &f.path(".codex/sessions/2026/11/01/rollout-a.jsonl"),
        &format!(
            "{{\"type\":\"session_meta\",\"payload\":{{\"cwd\":\"{}\"}}}}\n",
            both.display()
        ),
        200,
    );
    let s = scan(&f.roots);
    let rows = project_rows(s.report(), &[]);
    let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
    // When history is missing, preserve the trust status and leave the last-used time unknown.
    assert_eq!(names, ["both", "trusted", "undated"]);
    assert!(!row(&rows, "trusted").tools[0].used);
    assert_eq!(row(&rows, "trusted").last_used, None);
    let both = row(&rows, "both");
    let tools: Vec<ToolId> = both.tools.iter().map(|t| t.tool).collect();
    assert_eq!(tools, [ToolId::ClaudeCode, ToolId::Codex]);
    assert_eq!(both.last_used, Some(200));
    // The report preserves what the tool actually recorded so it can be checked against the
    // settings source.
    let recorded = &s.report().tools[0].setups[0].projects;
    assert_eq!(recorded.len(), 4);
}

#[test]
fn project_ids_and_records_use_the_same_path_equality_without_resolving_links() {
    let f = Fixture::new();
    let work = f.path("work");
    std::fs::create_dir_all(&work).unwrap();
    f.home(".claude/settings.json", "{}");
    let dir = work.display();
    f.home(".claude.json", &format!(
        r#"{{"projects":{{"{dir}":{{"hasTrustDialogAccepted":true}},"{dir}/":{{"hasTrustDialogAccepted":false,"lastSessionId":"a"}}}}}}"#
    ));
    f.home(".codex/config.toml", &format!(
        "[projects.\"{dir}/./\"]\ntrust_level = 'trusted'\n[projects.\"{dir}\"]\ntrust_level = 'untrusted'\n"
    ));
    write_at(&transcripts_of(&f, &work).join("a.jsonl"), "{}\n", 101);
    write_at(
        &transcripts_of(&f, &f.path("work-")).join("b.jsonl"),
        "{}\n",
        202,
    );
    let snapshot = scan(&f.roots);
    let rows = project_rows(snapshot.report(), &[]);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].tools.len(), 2);
    assert_eq!(rows[0].last_used, Some(101));
    assert_eq!(
        snapshot
            .report()
            .tools
            .iter()
            .filter(|tool| tool.available())
            .count(),
        2
    );
    for tool in snapshot
        .report()
        .tools
        .iter()
        .filter(|tool| tool.available())
    {
        let projects = &tool.setups[0].projects;
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].trust, Some(false));
        assert_eq!(projects[0].id, layerglass_core::project_id(&work));
    }
    f.link(&work, "alias");
    assert_ne!(
        layerglass_core::project_id(&work),
        layerglass_core::project_id(&f.path("alias"))
    );
}

#[test]
fn claude_requires_a_main_session_message_for_the_named_transcript() {
    let f = Fixture::new();
    f.home(".claude/settings.json", "{}");
    let record = |name: &str, mut message: serde_json::Value| {
        let path = f.path(name);
        std::fs::create_dir(&path).unwrap();
        message["cwd"] = serde_json::json!(path);
        write_at(
            &transcripts_of(&f, &path).join("main.jsonl"),
            &message.to_string(),
            10,
        );
    };
    record("unknown", serde_json::json!({}));
    record("queue", serde_json::json!({"type":"queue-operation"}));
    record(
        "side",
        serde_json::json!({"type":"user","isSidechain":true}),
    );
    record(
        "wrong",
        serde_json::json!({"type":"user","sessionId":"another"}),
    );
    for kind in ["user", "assistant", "attachment", "system"] {
        record(kind, serde_json::json!({"type":kind,"sessionId":"main"}));
    }
    let rows = project_rows(scan(&f.roots).report(), &[]);
    let names: Vec<_> = rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(names, ["assistant", "attachment", "system", "user"]);
}

#[test]
fn claude_checks_older_transcripts_after_a_mismatched_working_directory() {
    let f = Fixture::new();
    f.home(".claude/settings.json", "{}");
    f.home("work/README.md", "");
    let dir = f.path("work");
    let folder = transcripts_of(&f, &dir);
    for (id, cwd, time) in [
        ("old", dir, 10),
        ("moved", f.path("elsewhere"), 20),
        ("relative", "work".into(), 30),
    ] {
        let head = serde_json::json!({"type":"user","cwd":cwd});
        write_at(&folder.join(format!("{id}.jsonl")), &head.to_string(), time);
    }
    let rows = project_rows(scan(&f.roots).report(), &[]);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "work");
    assert_eq!(rows[0].last_used, Some(10));
}

#[test]
fn claude_sessions_add_usage_to_registered_projects_without_changing_trust() {
    let f = Fixture::new();
    f.home(".claude/settings.json", "{}");
    let mut projects = serde_json::json!({});
    for (name, accepted) in [
        ("empty", None),
        ("denied", Some(false)),
        ("trusted", Some(true)),
    ] {
        f.home(&format!("{name}/README.md"), "");
        let dir = f.path(name);
        let mut settings = serde_json::json!({});
        if let Some(value) = accepted {
            settings["hasTrustDialogAccepted"] = serde_json::json!(value);
        }
        projects[dir.to_str().unwrap()] = settings;
        let head = serde_json::json!({"type":"user","cwd":dir});
        write_at(
            &transcripts_of(&f, &dir).join("main.jsonl"),
            &head.to_string(),
            10,
        );
    }
    f.home(
        ".claude.json",
        &serde_json::json!({"projects":projects}).to_string(),
    );
    let rows = project_rows(scan(&f.roots).report(), &[]);
    assert_eq!(rows.len(), 3);
    for (name, trust) in [
        ("empty", None),
        ("denied", Some(false)),
        ("trusted", Some(true)),
    ] {
        let tool = &row(&rows, name).tools[0];
        assert_eq!(tool.trust, trust);
        assert!(tool.used);
        assert_eq!(tool.last_used, Some(10));
    }
}

#[test]
fn claude_keeps_each_project_time_when_chinese_names_share_a_transcript_folder() {
    let f = Fixture::new();
    f.home(".claude/settings.json", "{}");
    let folder = transcripts_of(&f, &f.path("甲乙"));
    for (name, time) in [("甲乙", 10), ("丙丁", 20), ("甲乙", 30)] {
        f.home(&format!("{name}/README.md"), "");
        let path = f.path(name);
        assert_eq!(transcripts_of(&f, &path), folder);
        let head = serde_json::json!({"type":"user","cwd":path});
        write_at(
            &folder.join(format!("{time}.jsonl")),
            &head.to_string(),
            time,
        );
    }
    write_at(&folder.join("empty.jsonl"), "{}", 40);
    for known in [false, true] {
        if known {
            let dir = f.path("丙丁");
            let info =
                serde_json::json!({"projects":{dir.to_str().unwrap():{"lastSessionId":"20"}}});
            f.home(".claude.json", &info.to_string());
        }
        let rows = project_rows(scan(&f.roots).report(), &[]);
        assert_eq!(rows.len(), 2);
        assert_eq!(row(&rows, "甲乙").last_used, Some(30));
        assert_eq!(row(&rows, "丙丁").last_used, Some(20));
    }
}

#[test]
fn claude_checks_at_most_twenty_bounded_transcript_headers_per_folder() {
    let f = Fixture::new();
    f.home(".claude/settings.json", "{}");
    for (name, newer) in [("within", 19), ("outside", 20), ("oversized", 0)] {
        f.home(&format!("{name}/README.md"), "");
        let dir = f.path(name);
        let folder = transcripts_of(&f, &dir);
        let head = serde_json::json!({"type":"user","cwd":dir});
        let prefix = if name == "oversized" {
            " ".repeat(256 * 1024)
        } else {
            String::new()
        };
        write_at(
            &folder.join("start.jsonl"),
            &format!("{prefix}{head}\n"),
            10,
        );
        for n in 0..newer {
            write_at(&folder.join(format!("newer{n}.jsonl")), "{}", 11 + n);
        }
    }
    let rows = project_rows(scan(&f.roots).report(), &[]);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "within");
    assert_eq!(rows[0].last_used, Some(10));
}
