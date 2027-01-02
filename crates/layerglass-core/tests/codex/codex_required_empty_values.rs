//! An empty managed table can select defaults. Both the configuration row and the merged sources
//! must preserve that explicit setting.

use crate::fixtures::Fixture;
use layerglass_core::model::{KindId, ToolId};
use layerglass_core::scan;

#[test]
fn an_empty_required_tool_result_table_replaces_the_user_value_and_keeps_its_row() {
    let f = Fixture::new();
    f.home(
        ".codex/config.toml",
        &format!(
            "[otel.tool_result]\nmax_bytes=9000\n[projects.\"{}\"]\ntrust_level=\"trusted\"\n",
            f.path("work/app").display()
        ),
    );
    f.home("work/app/README.md", "project");
    f.system("etc/codex/requirements.toml", "[otel.tool_result]\n");
    let scanned = scan(&f.roots);
    let setup = &scanned
        .report()
        .tools
        .iter()
        .find(|tool| tool.id == ToolId::Codex)
        .expect("Codex")
        .setups[0];
    let settings = setup.projects[0].settings.as_ref().expect("settings");
    assert!(
        !settings
            .merged
            .iter()
            .any(|row| row.key == "otel.tool_result.max_bytes")
    );
    let merged = settings
        .merged
        .iter()
        .find(|row| row.key == "otel.tool_result")
        .expect("empty table");
    assert!(merged.value.as_ref().unwrap().entries.is_empty());
    let config = setup
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::CodexConfig)
        .expect("config");
    let row = config
        .items
        .iter()
        .find(|item| item.id == merged.winner)
        .expect("source row");
    assert!(
        scanned
            .report()
            .files
            .iter()
            .any(|file| file.id == row.file && file.path.ends_with("requirements.toml"))
    );
}
