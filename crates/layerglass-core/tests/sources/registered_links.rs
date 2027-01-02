#![cfg(unix)]

use crate::fixtures::Fixture;
use crate::reported::read;
use layerglass_core::{
    PreviewDirectory,
    model::{Detail, MarkKind, ToolId},
    tool_name,
};

fn tool(name: &str) -> ToolId {
    ToolId::supported()
        .find(|&id| tool_name(id) == name)
        .unwrap()
}

#[test]
fn project_links_use_the_same_setup_then_shared_files() {
    let f = Fixture::new();
    f.home(
        ".config/opencode/AGENTS.md",
        "[other](../../.zcode/cli/config.json)",
    );
    f.home(
        ".zcode/AGENTS.md",
        "[other](../.config/opencode/opencode.json)",
    );
    f.home(".zcode/cli/config.json", "{}");
    f.home(".config/opencode/opencode.json", "{}");
    f.home(".codex/config.toml", "model='sample'");
    f.home(".codex/AGENTS.md", "[other](../.zcode/cli/config.json)");
    f.home(
        "repo/AGENTS.md",
        concat!(
            "[project](AGENTS.md)\n",
            "[personal](../.config/opencode/AGENTS.md)\n",
            "[personal](../.zcode/AGENTS.md)\n",
            "[shared](../.codex/config.toml)"
        ),
    );
    let grant = PreviewDirectory::open(&f.path("repo"), &f.roots).unwrap();
    for (name, own) in [("OpenCode", 1), ("ZCode", 2)] {
        let c = read(&f, name, Some(&grant));
        let scan = &c.scan;
        let file = c
            .files
            .iter()
            .find(|m| m.path == "~/repo/AGENTS.md")
            .unwrap();
        let view = scan.read_file_for_tool(&file.id, Some(tool(name))).unwrap();
        let links: Vec<_> = view
            .marks
            .iter()
            .filter(|m| m.kind == MarkKind::Link)
            .map(|m| m.file.as_deref())
            .collect();
        assert_eq!(links.len(), 4);
        assert_eq!(links[0], Some(file.id.as_str()));
        let personal = c
            .files
            .iter()
            .find(|m| m.name == "AGENTS.md" && m.path.starts_with("~/."))
            .unwrap();
        assert_eq!(links[own], Some(personal.id.as_str()));
        let other = scan
            .read_file_for_tool(&personal.id, Some(tool(name)))
            .unwrap();
        assert!(
            other
                .marks
                .iter()
                .any(|m| m.kind == MarkKind::Link && m.file.is_none()),
            "{name} {:?}",
            other.marks
        );
        assert_eq!(
            scan.read_file_for_tool(links[3].unwrap(), Some(tool(name)))
                .unwrap()
                .text,
            "model='sample'"
        );
        let codex = scan
            .report()
            .files
            .iter()
            .find(|m| {
                m.path == "~/.codex/AGENTS.md"
                    && scan.read_file_for_tool(&m.id, Some(tool("Codex"))).is_ok()
            })
            .unwrap();
        let view = scan
            .read_file_for_tool(&codex.id, Some(tool("Codex")))
            .unwrap();
        assert!(
            view.marks
                .iter()
                .any(|m| m.kind == MarkKind::Link && m.file.is_none())
        );
    }
}

#[test]
fn a_resource_row_does_not_offer_another_tools_id() {
    let f = Fixture::new();
    f.home(".claude/skills/demo/SKILL.md", "# demo");
    for n in 0..65 {
        f.home(&format!(".claude/skills/demo/a{n:02}.txt"), "filler");
    }
    f.home(".claude/skills/demo/guide.md", "guide");
    f.home(
        ".config/opencode/opencode.json",
        r#"{"instructions":["~/.claude/skills/demo/guide.md"]}"#,
    );
    let c = read(&f, "OpenCode", None);
    let scan = &c.scan;
    assert!(c.files.iter().any(|m| m.name == "guide.md"));
    let folder = scan
        .report()
        .tools
        .iter()
        .find(|t| t.id == tool("Claude Code"))
        .unwrap()
        .setups[0]
        .kinds
        .iter()
        .flat_map(|k| &k.items)
        .find_map(|i| match &i.detail {
            Detail::Skill(s) => s.folder.as_ref(),
            _ => None,
        })
        .unwrap();
    let page = scan.directory_page(&folder.id, 0).unwrap();
    let row = page.rows.iter().find(|r| r.name == "guide.md").unwrap();
    assert!(row.report_file.is_none());
}
