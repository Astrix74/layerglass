//! Scans a writable temporary home folder, opens files, reveals secrets one by one, and checks that
//! disk contents haven't changed. The crate's Clippy rules separately restrict writes, process
//! calls, and network access.

#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

#[path = "../sessions/matches.rs"]
mod matches;
#[path = "../sessions/fixture.rs"]
mod sessions;

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::fixtures::Fixture;
use layerglass_core::scan;
use matches::search;

type Snapshot = BTreeMap<PathBuf, (u64, Option<SystemTime>, u32, bool)>;

#[test]
fn reading_git_tracking_state_keeps_all_metadata_and_permissions_unchanged() {
    let fx = Fixture::new();
    fx.home(".claude/settings.json", "{}");
    fx.home("work/.git/config", "[core]\nignorecase = true\n");
    fx.bytes(
        "work/.git/index",
        &crate::fixtures::git::index(
            &[".claude/settings.local.json"],
            2,
            gix_index::hash::Kind::Sha1,
            &[],
        ),
    );
    fx.home(
        "work/.claude/settings.local.json",
        r#"{"permissions":{"allow":["Read"]}}"#,
    );
    fx.home("work/parent/child/.claude/settings.json", "{}");
    fx.home(
        ".claude.json",
        &serde_json::json!({"projects":{
            fx.path("work/parent").display().to_string(): {"hasTrustDialogAccepted":true},
            fx.path("work/parent/child").display().to_string(): {"lastSessionId":"fixture"}
        }})
        .to_string(),
    );
    let root = fx.roots.home.parent().unwrap();
    let before = snapshot(root);
    let scan = scan(&fx.roots);
    let _ = scan.watch_paths();
    for file in &scan.report().files {
        let _ = scan.read_file(&file.id);
    }
    assert_eq!(snapshot(root), before);
}

fn snapshot(root: &Path) -> Snapshot {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).expect("dir").flatten() {
            let path = entry.path();
            let meta = fs::symlink_metadata(&path).expect("meta");
            if meta.is_dir() {
                stack.push(path.clone());
            }
            let facts = (
                meta.len(),
                meta.modified().ok(),
                meta.permissions().mode(),
                meta.is_symlink(),
            );
            out.insert(path, facts);
        }
    }
    out
}

#[test]
fn listing_reading_and_searching_a_session_leave_the_tool_directory_untouched() {
    let f = Fixture::new();
    f.home(".claude/settings.json", "{}");
    let request = serde_json::json!({"type":"user", "cwd":f.path("shop"), "message":{"role":"user","content":"Request"}});
    let reply = serde_json::json!({"type":"assistant", "message":{"role":"assistant","content":[{"type":"text","text":"Done"}]}});
    let text = format!("{request}\n{reply}\n");
    let file = f.home(".claude/projects/-shop/sample.jsonl", &text);
    let root = f.path(".claude");
    let before = snapshot(&root);
    {
        let scan = scan(&f.roots);
        let setup = &scan.report().tools[0].setups[0].id;
        let (list, rows) = scan
            .sessions(setup, None, sessions::no_database(), &|| false)
            .unwrap();
        assert_eq!(rows.len(), 1);
        let mut session = list.open(&rows[0].id).unwrap();
        session.read(&|| false).unwrap();
        session.read(&|| false).unwrap();
        assert_eq!(session.words(0).unwrap(), "Request");
        assert_eq!(session.parts(0, true).unwrap()[0].text, "Done");
        assert_eq!(search(&session, "Done")[0].steps, [0]);
        let turns = session.turns();
        drop(session);
        let mut reopened = list.open(&rows[0].id).unwrap();
        reopened.read(&|| false).unwrap();
        assert_eq!(reopened.turns(), turns);
    }
    assert_eq!(snapshot(&root), before);
    assert_eq!(fs::read_to_string(file).unwrap(), text);
}

#[test]
fn reading_changes_nothing_on_disk() {
    let fx = Fixture::new();
    fx.home(
        ".agent-workflow/POLICY.md",
        "# Policy\napi_key: canary-1234567\n",
    );
    fx.home(
        ".claude/CLAUDE.md",
        "# Mine\n@~/.agent-workflow/POLICY.md\n[g](../notes/g.md)\n",
    );
    fx.home("notes/g.md", "# G\n");
    fx.home(".claude/rules/r.md", "---\npaths: [\"**\"]\n---\n# R\n");
    fx.system(
        "Library/Application Support/ClaudeCode/CLAUDE.md",
        "# Admin\n",
    );
    fx.system(
        "Library/Application Support/ClaudeCode/managed-settings.json",
        "{\"env\": {\"API_TOKEN\": \"managed-canary-1\"}}\n",
    );
    fx.system(
        "Library/Application Support/ClaudeCode/managed-settings.d/10-a.json",
        "{\"model\": \"sonnet\"}\n",
    );
    fx.home(
        ".claude/settings.json",
        "{\"theme\": \"custom:paper\", \"env\": {\"GITHUB_TOKEN\": \"canary-2\"}}\n",
    );
    fx.home(".claude/settings.local.json", "{\"broken\": }\n");
    let work = fx.roots.home.join("work");
    fx.home(
        ".claude.json",
        &format!(
            "{{\"customApiKeyResponses\": {{\"approved\": [\"canary-3\"]}}, \"projects\": {{\"{}\": {{\"hasTrustDialogAccepted\": true, \"mcpServers\": {{\"l\": {{\"command\": \"x\"}}}}}}, \"{}\": {{}}}}}}\n",
            work.display(),
            fx.roots.home.join("gone").display(),
        ),
    );
    fx.home("work/CLAUDE.md", "# Work\n@AGENTS.md\n");
    fx.home("work/AGENTS.md", "# Agents\n");
    fx.home("work/CLAUDE.local.md", "# Mine\n");
    fx.home("work/.claude/rules/r.md", "# R\n");
    fx.home("work/.claude/skills/p/SKILL.md", "---\nname: p\n---\n");
    fx.home(
        "work/.claude/agents/a.md",
        "---\nname: a\ndescription: d\n---\n",
    );
    fx.home(
        "work/.claude/settings.json",
        "{\"model\": \"haiku\", \"env\": {\"API_TOKEN\": \"canary-4\"}}\n",
    );
    fx.home(
        "work/.claude/settings.local.json",
        "{\"model\": \"opus\"}\n",
    );
    fx.home(
        "work/.mcp.json",
        "{\"mcpServers\": {\"m\": {\"command\": \"x\", \"env\": {\"API_TOKEN\": \"canary-5\"}}}}\n",
    );
    fx.home("work/.codex/config.toml", "model = \"gpt\"\n");
    fx.home(
        "work/.codex/rules/r.rules",
        "prefix_rule(pattern = [\"a\"])\n",
    );
    fx.home(
        ".claude/keybindings.json",
        "{\"bindings\": [{\"context\": \"Chat\", \"bindings\": {\"ctrl+e\": null}}]}\n",
    );
    fx.home(".claude/themes/paper.json", "{\"base\": \"light\"}\n");
    fx.home(
        ".codex/config.toml",
        &format!(
            "model = \"gpt\"\nnotify = [\"python3\", \"/nowhere/n.py\"]\n[mcp_servers.a]\ncommand = \"x\"\nenv = {{ API_TOKEN = \"canary-4\" }}\n[projects.\"{}\"]\ntrust_level = \"trusted\"\n",
            work.display(),
        ),
    );
    fx.home(".codex/AGENTS.md", "# Codex\n");
    fx.home(".codex/auth.json", "{\"auth_mode\": \"apikey\"}\n");
    fx.home(
        ".codex/hooks.json",
        "{\"hooks\": {\"Stop\": [{\"hooks\": [{\"type\": \"command\", \"command\": \"x\"}]}]}}\n",
    );
    fx.home(
        ".codex/rules/default.rules",
        "prefix_rule(pattern = [\"a\"])\n",
    );
    fx.home(".codex/agents/a.toml", "name = \"a\"\n");
    fx.home(".codex/memories/MEMORY.md", "# M\n");
    fx.home(".agents/skills/s/SKILL.md", "---\nname: s\n---\n");
    let root = fx.roots.home.parent().expect("base").to_path_buf();

    let before = snapshot(&root);
    let s = scan(&fx.roots);
    for file in &s.report().files {
        let view = s.read_file(&file.id).expect("view");
        for n in 0..file.secrets {
            s.reveal_secret(&file.id, n, &view.revision)
                .expect("secret");
        }
    }
    let setups: Vec<String> = s
        .report()
        .tools
        .iter()
        .flat_map(|tool| &tool.setups)
        .map(|setup| setup.id.clone())
        .collect();
    assert!(
        !s.search_text_until(&setups, &["policy".to_owned()], None, || false)
            .hits
            .is_empty()
    );
    let _ = s.watch_paths();
    let after = snapshot(&root);

    assert!(s.report().files.len() >= 10);
    // Both tools should read existing projects and leave missing project directories untouched.
    assert_eq!(
        s.report()
            .tools
            .iter()
            .filter(|tool| tool.available())
            .count(),
        2
    );
    for tool in s.report().tools.iter().filter(|tool| tool.available()) {
        let projects = &tool.setups[0].projects;
        assert!(
            projects
                .iter()
                .any(|p| p.name == "work" && !p.files.is_empty())
        );
    }
    assert_eq!(before, after, "reading changed something on disk");
}

#[test]
fn project_inheritance_stays_inside_the_fixture_roots() {
    let fixture = Fixture::new();
    // Keep the decoys in the same temporary directory but outside the declared home and system
    // roots.
    fixture.home("../CLAUDE.md", "# Outside fixture roots\n");
    fixture.home("../AGENTS.md", "# Outside fixture roots\n");
    fixture.home("../.git/HEAD", "ref: refs/heads/fixture\n");
    fixture.home("project/CLAUDE.md", "# Claude project\n");
    fixture.home("project/AGENTS.md", "# Codex project\n");
    let project = fixture.path("project");
    fixture.home(
        ".claude.json",
        &format!(
            r#"{{"projects":{{"{}":{{"hasTrustDialogAccepted":true}}}}}}"#,
            project.display()
        ),
    );
    fixture.home(".claude/settings.json", "{}");
    fixture.home(
        ".codex/config.toml",
        &format!(
            "[projects.\"{}\"]\ntrust_level = \"trusted\"\n",
            project.display()
        ),
    );
    let read = scan(&fixture.roots);
    assert!(
        read.report()
            .files
            .iter()
            .all(|file| !file.path.contains("../") && !file.path.contains("Outside fixture roots"))
    );
    let files = &read.report().files;
    assert!(files.iter().any(|file| file.path == "~/project/CLAUDE.md"));
    assert!(files.iter().any(|file| file.path == "~/project/AGENTS.md"));
    assert!(files.iter().all(|file| file.path.starts_with("~/")));
}

#[test]
fn command_references_and_expanded_folders_change_nothing_on_disk() {
    let f = Fixture::new();
    f.home(
        ".kimi-code/config.toml",
        "[[hooks]]\nevent='Stop'\ncommand='node ~/scripts/check.js'\n",
    );
    f.home("scripts/check.js", "test");
    f.home(
        ".kimi-code/skills/lint/SKILL.md",
        "---\nname: lint\ndescription: example\n---\n",
    );
    f.home(".kimi-code/skills/lint/data.txt", "data");
    let root = f.roots.home.parent().unwrap();
    let before = snapshot(root);
    let s = scan(&f.roots);
    let mut seen = (false, false);
    for i in s
        .report()
        .tools
        .iter()
        .flat_map(|t| &t.setups)
        .flat_map(|s| &s.kinds)
        .flat_map(|k| &k.items)
    {
        let layerglass_core::model::Detail::Declaration(row) = &i.detail else {
            continue;
        };
        if let Some(folder) = &row.contents {
            let page = s.directory_page(&folder.id, 0).unwrap();
            let entry = page.rows.iter().find(|r| r.name == "data.txt").unwrap();
            assert_eq!(s.file_page(&entry.id, 0, false).unwrap().text, "data");
            seen.0 = true;
        }
        for reference in i.uses() {
            assert_eq!(
                s.read_file(reference.file.as_ref().unwrap()).unwrap().text,
                "test"
            );
            seen.1 = true;
        }
    }
    assert_eq!(seen, (true, true));
    assert_eq!(snapshot(root), before);
}
