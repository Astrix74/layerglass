//! Checks default directories, locations declared in shell configuration, and additional setups the
//! user registers.
#![allow(clippy::disallowed_methods)] // Writes fixtures only in temporary directories.

use crate::fixtures::Fixture;
use layerglass_core::model::{Report, Setup, SetupHow, ToolId};
use layerglass_core::{is_tool_folder, scan};

fn setups(report: &Report) -> &[Setup] {
    &report
        .tools
        .iter()
        .find(|t| t.id == ToolId::ClaudeCode)
        .expect("Claude Code")
        .setups
}

#[test]
fn the_default_folder_is_always_first_and_its_global_config_sits_beside_it() {
    let f = Fixture::new();
    f.home(".claude/settings.json", "{}\n");
    let scan = scan(&f.roots);
    let list = setups(scan.report());
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].home, "~/.claude");
    assert_eq!(list[0].global, "~/.claude.json");
    assert_eq!(list[0].how, SetupHow::Default);
}

#[test]
fn a_shell_file_can_point_the_tool_somewhere_else() {
    let f = Fixture::new();
    f.home(".claude/settings.json", "{}\n");
    f.home(".claude-glm/settings.json", r#"{ "model": "glm" }"#);
    f.home(".claude-work/CLAUDE.md", "# Work\n");
    f.home(".claude-alias/CLAUDE.md", "# Alias\n");
    let abs = f.path(".claude-work");
    f.home(
        ".zshrc",
        &format!(
            "# export CLAUDE_CONFIG_DIR=~/.commented-out\nexport A=1 # CLAUDE_CONFIG_DIR=~/.claude-work\nexport CLAUDE_CONFIG_DIR=~/.claude-glm\nalias cw='CLAUDE_CONFIG_DIR=\"{}\" claude'\nexport CLAUDE_CONFIG_DIR=~/.missing\nexport CLAUDE_CONFIG_DIR=$WHO/knows\n",
            abs.display()
        ),
    );
    f.home(".bashrc", "CLAUDE_CONFIG_DIR=\"$HOME/.claude-alias\" claude\nexport CLAUDE_CONFIG_DIR=~/.claude-glm\n");
    let scan = scan(&f.roots);
    let list = setups(scan.report());
    let homes: Vec<&str> = list.iter().map(|s| s.home.as_str()).collect();
    // Combine declarations pointing to the same directory into one setup. Missing or unresolved
    // paths don't create setups.
    assert_eq!(
        homes,
        [
            "~/.claude",
            "~/.claude-glm",
            "~/.claude-work",
            "~/.claude-alias"
        ]
    );
    assert_eq!(
        list[1].how,
        SetupHow::Shell {
            file: "~/.zshrc".to_owned(),
            variable: "CLAUDE_CONFIG_DIR".to_owned()
        }
    );
    assert_eq!(list[1].global, "~/.claude-glm/.claude.json");
    // Shell files locate setups but stay separate from the tool's configuration.
    assert!(!scan.report().files.iter().any(|m| m.name == ".zshrc"));
}

#[test]
fn an_added_folder_is_a_setup_of_its_own_with_its_own_content() {
    let mut f = Fixture::new();
    f.home(".claude/settings.json", r#"{ "model": "opus" }"#);
    f.home(".claude/CLAUDE.md", "# Default\n");
    f.home("orca/home/settings.json", r#"{ "model": "sonnet" }"#);
    f.home(
        "orca/home/.claude.json",
        r#"{ "mcpServers": { "only-here": { "command": "x" } } }"#,
    );
    f.home(
        "orca/home/skills/own/SKILL.md",
        "---\ndescription: Own\n---\n",
    );
    let added = f.path("orca/home");
    f.roots.added.push(added.clone());
    // Registering a directory repeatedly or registering the default directory again should leave
    // one setup per directory.
    f.roots.added.push(added);
    f.roots.added.push(f.path(".claude"));
    let scan = scan(&f.roots);
    let list = setups(scan.report());
    assert_eq!(list.len(), 2);
    assert_eq!(list[1].how, SetupHow::Added);
    assert_eq!(list[1].home, "~/orca/home");
    assert_eq!(list[1].global, "~/orca/home/.claude.json");
    let kind = |s: &Setup, id: layerglass_core::model::KindId| {
        s.kinds
            .iter()
            .find(|k| k.id == id)
            .expect("kind")
            .items
            .len()
    };
    use layerglass_core::model::KindId as K;
    assert_eq!(kind(&list[0], K::Skills), 0);
    assert_eq!(kind(&list[1], K::Skills), 1);
    assert_eq!(kind(&list[0], K::Mcp), 0);
    assert_eq!(kind(&list[1], K::Mcp), 1);
    assert_eq!(
        scan.added_folder(&scan.report().registered_folders[0].id),
        Some(f.path("orca/home").as_path())
    );
    assert_eq!(scan.added_folder(&list[0].id), None);
    // Different paths to the same directory should still identify the setup that actually reads it.
    assert_eq!(
        scan.setup_of_folder(&f.path("orca/./home/../home")),
        Some(list[1].id.as_str())
    );
    assert_eq!(
        scan.setup_of_folder(&f.path(".claude")),
        Some(list[0].id.as_str())
    );
    assert_eq!(scan.setup_of_folder(&f.path("orca")), None);
}

#[test]
fn a_command_can_name_a_file_through_the_variable_that_moved_the_folder() {
    let mut f = Fixture::new();
    f.home(
        "moved/settings.json",
        r#"{ "hooks": { "Stop": [ { "hooks": [
          { "type": "command", "command": "\"$CLAUDE_CONFIG_DIR/hooks/guard.sh\"" }
        ] } ] } }"#,
    );
    f.home("moved/hooks/guard.sh", "#!/bin/sh\n");
    f.roots.added.push(f.path("moved"));
    let scan = scan(&f.roots);
    let list = setups(scan.report());
    let moved = list.last().expect("the added setup");
    let hooks = moved
        .kinds
        .iter()
        .find(|k| k.id == layerglass_core::model::KindId::Hooks)
        .expect("hooks");
    let layerglass_core::model::Detail::Hook(hook) = &hooks.items[0].detail else {
        panic!("not a hook");
    };
    assert_eq!(hook.uses[0].state, layerglass_core::model::UseState::Found);
    assert_eq!(hook.uses[0].text, "~/moved/hooks/guard.sh");
}

#[test]
fn a_missing_default_folder_stays_only_when_there_is_nothing_else() {
    let mut f = Fixture::new();
    assert_eq!(setups(scan(&f.roots).report()).len(), 1);
    f.home("orca/settings.json", "{}\n");
    f.roots.added.push(f.path("orca"));
    let scan = scan(&f.roots);
    let list = setups(scan.report());
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].how, SetupHow::Added);
}

#[test]
fn only_a_folder_that_holds_the_tools_files_is_for_it() {
    let f = Fixture::new();
    f.home("a/settings.json", "{}\n");
    f.home("b/.claude.json", "{}\n");
    // Simulate a project root with an instruction file and separate .claude settings.
    f.home("project/CLAUDE.md", "# P\n");
    f.home("project2/CLAUDE.md", "# P\n");
    f.home("project2/settings.json", "{}\n");
    f.home("project2/.claude/settings.json", "{}\n");
    // Simulate a home folder with .claude.json alongside the .claude directory.
    f.home("someone/.claude.json", "{}\n");
    f.home("someone/.claude/settings.json", "{}\n");
    f.home("d/notes.txt", "n\n");
    for (name, expected) in [
        ("a", true),
        ("b", true),
        ("project", false),
        ("project2", false),
        ("someone", false),
        ("someone/.claude", true),
        ("d", false),
    ] {
        assert_eq!(is_tool_folder(&f.path(name)), expected, "{name}");
    }
}

#[test]
fn a_file_two_setups_read_labels_each_place_once() {
    let mut f = Fixture::new();
    // Two setups reference the same plugin installation directory.
    let root = f.path(".claude/plugins/cache/m/p/1.0.0");
    let record = format!(
        r#"{{ "plugins": {{ "p@m": [{{ "scope": "user", "installPath": "{}" }}] }} }}"#,
        root.display()
    );
    f.home(".claude/plugins/installed_plugins.json", &record);
    f.home("other/plugins/installed_plugins.json", &record);
    f.enable_plugin("p@m");
    f.home("other/settings.json", r#"{"enabledPlugins":{"p@m":true}}"#);
    f.home(
        ".claude/plugins/cache/m/p/1.0.0/.mcp.json",
        r#"{ "db": { "command": "x" } }"#,
    );
    f.roots.added.push(f.path("other"));
    let scan = scan(&f.roots);
    let report = scan.report();
    let file = report
        .files
        .iter()
        .find(|m| m.name == ".mcp.json")
        .expect("listed");
    let view = scan.read_file(&file.id).expect("view");
    let labels = view
        .marks
        .iter()
        .filter(|m| m.kind == layerglass_core::model::MarkKind::Defines)
        .count();
    assert_eq!(labels, 1);
}

#[test]
fn a_folder_holding_both_tools_files_is_always_found_as_claude_codes_setup() {
    let mut f = Fixture::new();
    f.home("both/settings.json", r#"{ "model": "opus" }"#);
    f.home("both/config.toml", "model = \"gpt\"\n");
    f.roots.added.push(f.path("both"));
    // Setups are stored in a map. Repeated queries with identical inputs should return consistent
    // results.
    for _ in 0..8 {
        let scan = scan(&f.roots);
        let claude = scan.report().tools[0]
            .setups
            .iter()
            .find(|s| s.home.ends_with("both"))
            .expect("Claude Code's setup for the folder")
            .id
            .clone();
        assert!(
            scan.report().tools[1]
                .setups
                .iter()
                .any(|s| s.home.ends_with("both")),
            "the folder is a Codex setup too"
        );
        assert_eq!(scan.setup_of_folder(&f.path("both")), Some(claude.as_str()));
    }
}
