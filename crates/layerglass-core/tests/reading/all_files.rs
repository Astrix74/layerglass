//! Checks that "Source files" includes all sources read for this setup and excludes unrelated
//! files.
#![allow(clippy::disallowed_methods)] // Writes fixtures only in temporary directories.

use crate::fixtures::Fixture;
use layerglass_core::model::{KindId, Report, SetupFile};
use layerglass_core::scan;

fn listed<'a>(report: &'a Report, path: &str) -> Option<&'a SetupFile> {
    let meta = report.files.iter().find(|m| m.path == path)?;
    report.tools[0].setups[0]
        .files
        .iter()
        .find(|f| f.file == meta.id)
}

#[test]
fn every_file_read_is_listed_with_the_kinds_it_belongs_to() {
    let f = Fixture::new();
    f.home(
        ".claude/CLAUDE.md",
        "Read [the guide](guide.md)\n@notes.md\n",
    );
    f.home(".claude/notes.md", "# Notes\n");
    f.home(".claude/guide.md", "# Guide\n");
    f.home(".claude/hooks/guard.sh", "#!/bin/sh\n");
    f.home(".claude/statusline.sh", "#!/bin/sh\n");
    f.home(
        ".claude/settings.json",
        r#"{
          "crossSessionInbound": "hold",
          "statusLine": { "type": "command", "command": "~/.claude/statusline.sh" },
          "hooks": { "Stop": [ { "hooks": [ { "type": "command", "command": "~/.claude/hooks/guard.sh" } ] } ] }
        }"#,
    );
    f.home(
        ".claude.json",
        r#"{ "mcpServers": { "a": { "command": "x" } }, "autoConnectIde": true }"#,
    );
    f.home(
        ".claude/skills/one/SKILL.md",
        "---\ndescription: One\n---\n",
    );
    f.home(".claude/skills/one/scripts/run.sh", "#!/bin/sh\n");
    f.home(".claude/keybindings.json", r#"{ "bindings": [] }"#);
    f.home(".claude/plugins/known_marketplaces.json", "{}\n");
    f.home(
        ".claude/plugins/installed_plugins.json",
        r#"{ "plugins": {} }"#,
    );
    f.home(".claude/plugins/plugin-directory-bindings.json", "{}\n");
    let scan = scan(&f.roots);
    let report = scan.report();
    let kinds = |path: &str| {
        listed(report, path)
            .unwrap_or_else(|| panic!("{path} isn't listed"))
            .kinds
            .clone()
    };
    assert_eq!(kinds("~/.claude/CLAUDE.md"), [KindId::ClaudeMd]);
    assert_eq!(kinds("~/.claude/notes.md"), [KindId::ClaudeMd]);
    assert_eq!(kinds("~/.claude/guide.md"), [KindId::ClaudeMd]);
    // Classify a settings file under settings first, even if it contains other declarations.
    assert_eq!(
        kinds("~/.claude/settings.json"),
        [KindId::Settings, KindId::Messaging, KindId::Hooks]
    );
    assert_eq!(kinds("~/.claude.json"), [KindId::Settings, KindId::Mcp]);
    assert_eq!(kinds("~/.claude/hooks/guard.sh"), [KindId::Hooks]);
    assert_eq!(kinds("~/.claude/statusline.sh"), [KindId::Settings]);
    assert_eq!(kinds("~/.claude/skills/one/SKILL.md"), [KindId::Skills]);
    assert_eq!(
        kinds("~/.claude/skills/one/scripts/run.sh"),
        [KindId::Skills]
    );
    assert_eq!(kinds("~/.claude/keybindings.json"), [KindId::Settings]);
    for record in [
        "known_marketplaces.json",
        "installed_plugins.json",
        "plugin-directory-bindings.json",
    ] {
        assert_eq!(
            kinds(&format!("~/.claude/plugins/{record}")),
            [KindId::Plugins]
        );
    }
    // List every file in the report exactly once.
    let setup = &report.tools[0].setups[0];
    assert_eq!(setup.files.len(), report.files.len());
    let mut ids: Vec<&str> = setup.files.iter().map(|x| x.file.as_str()).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), report.files.len());
}

#[test]
fn what_claude_code_writes_for_itself_is_not_listed() {
    let f = Fixture::new();
    f.home(".claude/settings.json", "{}\n");
    for own in [
        "history.jsonl",
        "projects/x/session.jsonl",
        "file-history/a/b.txt",
        "cache/changelog.md",
        "debug/latest.txt",
        "stats-cache.json",
        "mcp-needs-auth-cache.json",
        ".last-cleanup",
        "plans/old.md",
        "todos/t.json",
        "session-env/e.sh",
        "plugins/plugin-catalog-cache.json",
        "plugins/data/p/x.json",
        "plugins/cache/m/orphan/1.0.0/README.md",
        "plugins/marketplaces/m/plugins/x/README.md",
    ] {
        f.home(&format!(".claude/{own}"), "x\n");
    }
    let scan = scan(&f.roots);
    let report = scan.report();
    let paths: Vec<&str> = report.files.iter().map(|m| m.path.as_str()).collect();
    assert_eq!(paths, ["~/.claude/settings.json"]);
}

#[test]
fn another_accounts_synced_skills_are_there_but_dont_count() {
    let f = Fixture::new();
    f.home(
        ".claude.json",
        r#"{ "oauthAccount": { "organizationUuid": "o", "accountUuid": "a" } }"#,
    );
    f.home(
        ".claude/skills/synced/o_a/pdf/SKILL.md",
        "---\nname: pdf\n---\n",
    );
    f.home(
        ".claude/skills/synced/x_y/xlsx/SKILL.md",
        "---\nname: xlsx\n---\n",
    );
    let scan = scan(&f.roots);
    let report = scan.report();
    let mine = listed(report, "~/.claude/skills/synced/o_a/pdf/SKILL.md").expect("mine");
    assert!(!mine.idle);
    let other = listed(report, "~/.claude/skills/synced/x_y/xlsx/SKILL.md").expect("theirs");
    assert!(other.idle);
    assert_eq!(other.kinds, [KindId::Skills]);
}

#[test]
fn when_the_account_cant_be_read_no_synced_folder_is_called_someone_elses() {
    let f = Fixture::new();
    f.home(".claude.json", "{ \"oauthAccount\": ");
    f.home(
        ".claude/skills/synced/o_a/pdf/SKILL.md",
        "---\nname: pdf\n---\n",
    );
    let scan = scan(&f.roots);
    let report = scan.report();
    let file = listed(report, "~/.claude/skills/synced/o_a/pdf/SKILL.md").expect("listed");
    assert!(!file.idle);
}

#[test]
fn a_plugin_that_doesnt_load_leaves_its_files_not_in_effect() {
    let f = Fixture::new();
    let root = ".claude/plugins/cache/m/p/1.0.0";
    f.home(
        ".claude/plugins/installed_plugins.json",
        &format!(
            r#"{{ "plugins": {{ "p@m": [{{ "scope": "user", "installPath": "{}" }}] }} }}"#,
            f.path(root).display()
        ),
    );
    f.home(
        &format!("{root}/.claude-plugin/plugin.json"),
        r#"{ "name": "p" }"#,
    );
    f.home(&format!("{root}/README.md"), "# Read me\n");
    f.home(
        ".claude/settings.json",
        r#"{ "enabledPlugins": { "p@m": false } }"#,
    );
    let off = scan(&f.roots);
    let path = |name: &str| format!("~/{root}/{name}");
    for name in ["README.md", ".claude-plugin/plugin.json"] {
        assert!(
            listed(off.report(), &path(name)).expect(name).idle,
            "{name}"
        );
    }
    f.home(
        ".claude/settings.json",
        r#"{ "enabledPlugins": { "p@m": true } }"#,
    );
    let on = scan(&f.roots);
    for name in ["README.md", ".claude-plugin/plugin.json"] {
        assert!(
            !listed(on.report(), &path(name)).expect(name).idle,
            "{name}"
        );
    }
}

#[test]
fn a_credential_in_a_folder_is_not_listed_among_all_the_files() {
    let f = Fixture::new();
    f.home(
        ".claude/skills/one/SKILL.md",
        "---\ndescription: One\n---\n",
    );
    f.home(".claude/skills/one/.env", "A=b\n");
    f.home(".claude/skills/one/id_rsa", "x\n");
    let scan = scan(&f.roots);
    let report = scan.report();
    assert!(listed(report, "~/.claude/skills/one/SKILL.md").is_some());
    assert!(listed(report, "~/.claude/skills/one/.env").is_none());
    assert!(listed(report, "~/.claude/skills/one/id_rsa").is_none());
}

#[test]
fn a_projects_worktreeinclude_is_listed_among_its_files_without_a_kind() {
    let f = Fixture::new();
    let dir = f.path("work/app");
    f.home("work/app/.worktreeinclude", ".env\n");
    f.home(
        ".claude.json",
        &format!(
            r#"{{ "projects": {{ "{}": {{ "hasTrustDialogAccepted": true }} }} }}"#,
            dir.display()
        ),
    );
    f.home(".claude/settings.json", "{}\n");
    let scan = scan(&f.roots);
    let report = scan.report();
    let meta = report
        .files
        .iter()
        .find(|m| m.path == "~/work/app/.worktreeinclude")
        .expect("read");
    let project = &report.tools[0].setups[0].projects[0];
    let file = project
        .files
        .iter()
        .find(|x| x.file == meta.id)
        .expect("listed among the project's files");
    assert!(file.kinds.is_empty());
    assert!(!file.idle);
    assert!(
        project
            .kinds
            .iter()
            .all(|k| k.items.iter().all(|i| i.file != meta.id))
    );
    // Reread the project when .worktreeinclude is added or modified.
    assert!(
        scan.watch_paths()
            .iter()
            .any(|w| w.path == dir && w.only.contains(&".worktreeinclude"))
    );
}

#[test]
fn a_file_only_linked_to_is_marked_as_linked_and_one_that_is_also_read_is_not() {
    let f = Fixture::new();
    f.home(
        ".claude/CLAUDE.md",
        "Read [the guide](guide.md), [the notes](notes.md), [the rule](rules/style.md) and [the hook](hooks/guard.sh)\n@notes.md\n",
    );
    f.home(".claude/guide.md", "# Guide\n");
    f.home(".claude/notes.md", "# Notes\n");
    f.home(".claude/rules/style.md", "# Style\n");
    f.home(".claude/hooks/guard.sh", "#!/bin/sh\n");
    f.home(
        ".claude/settings.json",
        r#"{ "hooks": { "Stop": [ { "hooks": [ { "type": "command", "command": "~/.claude/hooks/guard.sh" } ] } ] } }"#,
    );
    let scan = scan(&f.roots);
    let report = scan.report();
    let linked = |path: &str| listed(report, path).expect(path).linked;
    // An ordinary Markdown link lets the user open the guide on demand. It doesn't mean the guide
    // loads with the instructions.
    assert!(linked("~/.claude/guide.md"));
    // A separate import loads the notes. The rule is itself an instruction file, and a hook names
    // the script to run.
    assert!(!linked("~/.claude/notes.md"));
    assert!(!linked("~/.claude/rules/style.md"));
    assert!(!linked("~/.claude/hooks/guard.sh"));
    assert!(!linked("~/.claude/CLAUDE.md"));
}
