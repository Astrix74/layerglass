//! A deeply nested configuration file may fail to parse. It must never exhaust the stack or affect
//! other files in the same scan.

use crate::fixtures::Fixture;
use layerglass_core::{scan, tool_name};

/// Far beyond every parser's nesting limit. Unbounded recursion would exhaust the test thread's 2
/// MB stack first.
const LAYERS: usize = 100_000;

/// Nests the same pair of delimiters `LAYERS` levels deep around a number.
fn nested(open: &str, close: &str) -> String {
    format!("{}1{}", open.repeat(LAYERS), close.repeat(LAYERS))
}

#[test]
fn deep_json_in_any_tool_leaves_the_other_files_readable() {
    let f = Fixture::new();
    let lists = nested("[", "]");
    let objects = nested(r#"{"a":"#, "}");
    f.home(".claude/settings.json", &objects);
    f.home(".claude.json", &lists);
    f.home(".codex/.codex-global-state.json", &objects);
    f.home(".config/opencode/opencode.json", &objects);
    f.home(".config/opencode/opencode.jsonc", &lists);
    f.home(".zcode/cli/config.json", &objects);
    f.home(".kimi-code/mcp.json", &objects);
    f.home(".openclaw/openclaw.json", &objects);
    f.home(".gemini/antigravity-cli/settings.json", &objects);
    f.home(".claude/skills/kept/SKILL.md", "---\nname: kept\n---\nbody");

    let scan = scan(&f.roots);
    let paths: Vec<_> = scan.report().files.iter().map(|x| &x.path).collect();
    assert!(paths.iter().any(|p| p.ends_with("/kept/SKILL.md")));
    assert!(paths.iter().any(|p| p.ends_with("/opencode.json")));
}

#[test]
fn deep_toml_and_yaml_leave_the_other_files_readable() {
    let f = Fixture::new();
    let lists = nested("[", "]");
    f.home(".codex/config.toml", &format!("a = {lists}\n"));
    f.home(".kimi-code/config.toml", &format!("a = {lists}\n"));
    f.home(
        ".claude/skills/deep/SKILL.md",
        &format!("---\nname: {lists}\n---\nbody"),
    );
    f.home(".claude/skills/kept/SKILL.md", "---\nname: kept\n---\nbody");

    let scan = scan(&f.roots);
    let paths: Vec<_> = scan.report().files.iter().map(|x| &x.path).collect();
    assert!(paths.iter().any(|p| p.ends_with("/kept/SKILL.md")));
    assert!(paths.iter().any(|p| p.ends_with("/.codex/config.toml")));
}

#[test]
fn a_deep_file_declares_nothing_for_its_tool() {
    let f = Fixture::new();
    f.home(
        ".config/opencode/opencode.json",
        &format!(
            r#"{{"mcp":{{"docs":{{"command":["x"]}}}},"a":{}}}"#,
            nested("[", "]")
        ),
    );
    let snapshot = scan(&f.roots);
    let report = snapshot.report();
    let file = report
        .files
        .iter()
        .find(|f| f.path.ends_with("/opencode.json"))
        .unwrap();
    let setup = &report
        .tools
        .iter()
        .find(|t| tool_name(t.id) == "OpenCode")
        .unwrap()
        .setups[0];
    assert!(setup.files.iter().any(|f| f.file == file.id));
    assert!(
        setup
            .kinds
            .iter()
            .flat_map(|k| &k.items)
            .all(|i| i.file != file.id || i.name != "docs")
    );
}
