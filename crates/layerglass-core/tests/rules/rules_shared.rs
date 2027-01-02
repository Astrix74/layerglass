//! When two tools load the same file on disk, each item identifies the other tool that reads it.
#![allow(clippy::disallowed_methods)] // Writes fixtures only in temporary directories.

use crate::fixtures::Fixture;
use layerglass_core::model::{KindId, MarkKind, Report, SharedWith, ToolId};
use layerglass_core::rules::shared_with;
use layerglass_core::scan;

/// Finds an item ID by kind and name in the specified tool's first setup.
fn item_id(report: &Report, tool: ToolId, kind: KindId, name: &str) -> String {
    report
        .tools
        .iter()
        .find(|t| t.id == tool)
        .and_then(|t| t.setups.first())
        .and_then(|s| s.kinds.iter().find(|k| k.id == kind))
        .and_then(|k| k.items.iter().find(|i| i.name == name))
        .unwrap_or_else(|| panic!("no {name}"))
        .id
        .clone()
}

/// Returns records showing that another tool also reads the specified tool's item.
fn of<'a>(shared: &'a [SharedWith], tool: ToolId, target: &str) -> Vec<&'a SharedWith> {
    shared
        .iter()
        .filter(|s| s.tool == tool && s.target == target)
        .collect()
}

#[test]
fn a_skill_both_tools_link_to_is_shared_on_both_sides() {
    let f = Fixture::new();
    let real = f.home(
        "tools/browser/SKILL.md",
        "---\nname: browser\ndescription: Opens pages.\n---\n\n# browser\n",
    );
    let folder = real.parent().expect("folder").to_path_buf();
    f.link(&folder, ".claude/skills/browser");
    f.link(&folder, ".agents/skills/browser");
    f.home(".codex/config.toml", "model = \"gpt\"\n");
    let s = scan(&f.roots);
    let report = s.report();
    let shared = shared_with(report, &[], None);
    let claude = item_id(report, ToolId::ClaudeCode, KindId::Skills, "browser");
    let codex = item_id(report, ToolId::Codex, KindId::CodexSkills, "browser");
    // Each side should identify the other tool and its corresponding item ID.
    let from_claude = of(&shared, ToolId::ClaudeCode, &claude);
    assert_eq!(from_claude.len(), 1);
    assert_eq!(from_claude[0].by, ToolId::Codex);
    assert_eq!(from_claude[0].item.as_deref(), Some(codex.as_str()));
    assert_eq!(from_claude[0].kind, Some(KindId::CodexSkills));
    let from_codex = of(&shared, ToolId::Codex, &codex);
    assert_eq!(from_codex.len(), 1);
    assert_eq!(from_codex[0].by, ToolId::ClaudeCode);
    assert_eq!(from_codex[0].item.as_deref(), Some(claude.as_str()));
    // The tools use different entry paths and therefore different file IDs. Only resolving the
    // links reveals that both paths lead to the same file.
    assert_ne!(from_claude[0].file, from_codex[0].file);
}

#[test]
fn two_copies_with_the_same_text_are_not_shared() {
    let f = Fixture::new();
    let text = "---\nname: browser\ndescription: Opens pages.\n---\n\n# browser\n";
    f.home(".claude/skills/browser/SKILL.md", text);
    f.home(".agents/skills/browser/SKILL.md", text);
    f.home(".codex/config.toml", "model = \"gpt\"\n");
    let s = scan(&f.roots);
    assert_eq!(shared_with(s.report(), &[], None), Vec::new());
}

#[test]
fn a_projects_agents_md_that_claude_code_imports_is_shared_in_that_project_only() {
    let f = Fixture::new();
    f.home(".claude/settings.json", "{}");
    f.home("work/app/CLAUDE.md", "@AGENTS.md\n");
    let agents = f.home("work/app/AGENTS.md", "# Rules\n");
    let dir = f.path("work/app");
    f.home(
        ".claude.json",
        &format!(
            r#"{{ "projects": {{ "{}": {{ "hasTrustDialogAccepted": true, "lastSessionId": "s" }} }} }}"#,
            dir.display()
        ),
    );
    f.home(
        ".codex/config.toml",
        &format!(
            "[projects.\"{}\"]\ntrust_level = \"trusted\"\n",
            dir.display()
        ),
    );
    let s = scan(&f.roots);
    let report = s.report();
    let project = report.tools[0].setups[0].projects[0].id.clone();
    assert_eq!(
        report.tools[1].setups[0].projects[0].id, project,
        "both tools record the folder as the same project"
    );
    let file = report
        .files
        .iter()
        .find(|m| m.path.ends_with("work/app/AGENTS.md"))
        .unwrap_or_else(|| panic!("no file for {}", agents.display()))
        .id
        .clone();
    let shared = shared_with(report, &[], Some(&project));
    let instruction = |tool: usize, kind: KindId| {
        report.tools[tool].setups[0].projects[0]
            .kinds
            .iter()
            .find(|k| k.id == kind)
            .unwrap()
            .items
            .iter()
            .find(|i| i.file == file)
            .unwrap()
    };
    let claude = instruction(0, KindId::ClaudeMd);
    let codex = instruction(1, KindId::CodexInstructions);
    assert!(codex.lines.is_some());
    for (tool, from, to, kind) in [
        (ToolId::ClaudeCode, claude, codex, KindId::CodexInstructions),
        (ToolId::Codex, codex, claude, KindId::ClaudeMd),
    ] {
        let targets = of(&shared, tool, &from.id);
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].item.as_ref(), Some(&to.id));
        assert_eq!(targets[0].kind, Some(kind));
    }
    // Both tools use the same entry path, so the sharing records on both sides should point to the
    // same file ID.
    assert!(
        of(&shared, ToolId::ClaudeCode, &file)
            .iter()
            .any(|s| s.by == ToolId::Codex)
    );
    assert!(
        of(&shared, ToolId::Codex, &file)
            .iter()
            .any(|s| s.by == ToolId::ClaudeCode)
    );
    // The tool page doesn't read project-only files, so it omits this sharing relationship.
    assert_eq!(shared_with(report, &[], None), Vec::new());
}

/// Creates a fixture where both tools have used work/app. Codex reads the project's AGENTS.md, and
/// the supplied text becomes the project's CLAUDE.md.
fn project_with(claude_md: &str) -> Fixture {
    let f = Fixture::new();
    f.home("work/app/CLAUDE.md", claude_md);
    f.home("work/app/AGENTS.md", "# Rules\n");
    let dir = f.path("work/app");
    f.home(
        ".claude.json",
        &format!(
            r#"{{ "projects": {{ "{}": {{ "hasTrustDialogAccepted": true, "lastSessionId": "s" }} }} }}"#,
            dir.display()
        ),
    );
    f.home(
        ".codex/config.toml",
        &format!(
            "[projects.\"{}\"]\ntrust_level = \"trusted\"\n",
            dir.display()
        ),
    );
    f
}

/// Finds a file ID in the report by the end of its display path.
fn file_id(report: &Report, end: &str) -> String {
    report
        .files
        .iter()
        .find(|m| m.path.ends_with(end))
        .unwrap_or_else(|| panic!("no file ending in {end}"))
        .id
        .clone()
}

#[test]
fn a_shared_agents_file_keeps_claudes_nested_import_and_codex_reads_it_as_text() {
    let f = project_with("@AGENTS.md\n");
    f.home(".claude/settings.json", "{}");
    f.home("work/app/AGENTS.md", "@third.md\n[notes](notes.md)\n");
    f.home("work/app/third.md", "Third instruction\n");
    f.home("work/app/notes.md", "Notes\n");
    let scan = scan(&f.roots);
    let agents = file_id(scan.report(), "work/app/AGENTS.md");
    let third = file_id(scan.report(), "work/app/third.md");
    let claude = scan
        .read_file_for_tool(&agents, Some(ToolId::ClaudeCode))
        .unwrap();
    let codex = scan
        .read_file_for_tool(&agents, Some(ToolId::Codex))
        .unwrap();
    let import = claude
        .marks
        .iter()
        .find(|m| m.kind == MarkKind::Import)
        .unwrap();
    assert_eq!(import.file.as_deref(), Some(third.as_str()));
    assert!(import.item.is_some());
    assert!(!codex.marks.iter().any(|m| m.kind == MarkKind::Import));
    assert!(codex.marks.iter().any(|m| m.kind == MarkKind::Link));
    assert_eq!(claude.text, codex.text);
    assert_eq!(claude.revision, codex.revision);

    std::fs::remove_file(f.path("work/app/third.md")).unwrap();
    let refreshed = layerglass_core::scan(&f.roots)
        .read_file_for_tool(&agents, Some(ToolId::ClaudeCode))
        .unwrap();
    assert_eq!(refreshed.revision, claude.revision);
    assert!(
        refreshed
            .marks
            .iter()
            .any(|m| m.kind == MarkKind::Missing && m.file.is_none())
    );
}

#[test]
fn a_file_claude_code_only_links_to_isnt_one_it_reads() {
    // Ordinary Markdown links open on demand. An @ import loads with CLAUDE.md.
    let f = project_with("See [the rules](AGENTS.md).\n");
    f.home(".claude/settings.json", "{}");
    let s = scan(&f.roots);
    let report = s.report();
    let project = report.tools[0].setups[0].projects[0].id.clone();
    let agents = file_id(report, "work/app/AGENTS.md");
    let shared = shared_with(report, &[], Some(&project));
    assert_eq!(
        of(&shared, ToolId::Codex, &agents),
        Vec::<&SharedWith>::new()
    );
    assert_eq!(
        of(&shared, ToolId::ClaudeCode, &agents),
        Vec::<&SharedWith>::new()
    );
}

#[test]
fn a_tool_that_isnt_installed_is_never_said_to_read_a_file() {
    // Leave only ~/.claude.json for Claude Code, with no default settings directory or installed
    // executable.
    let f = project_with("@AGENTS.md\n");
    let s = scan(&f.roots);
    let report = s.report();
    assert_eq!(
        report.tools[0].status,
        layerglass_core::model::ToolStatus::GlobalRecordOnly
    );
    let project = report.tools[1].setups[0].projects[0].id.clone();
    let view = |tool| layerglass_core::rules::project_view(report, &[], tool, &project);
    assert!(view(ToolId::ClaudeCode).is_none());
    assert!(view(ToolId::Codex).unwrap().1.sources.iter().all(|source| {
        source
            .entries
            .iter()
            .all(|entry| entry.tool != ToolId::ClaudeCode)
    }));
    assert_eq!(shared_with(report, &[], Some(&project)), Vec::new());
}

#[test]
fn both_imports_point_to_one_active_shared_instruction() {
    // Both instruction files point to the same effective item. Default mode no longer creates a
    // separate direct candidate that could look unloaded.
    let f = project_with("@AGENTS.md\n");
    f.home("work/app/CLAUDE.local.md", "@AGENTS.md\n");
    f.home(".claude/settings.json", "{}");
    let s = scan(&f.roots);
    let report = s.report();
    let setup = &report.tools[0].setups[0];
    let project = &setup.projects[0];
    let agents = file_id(report, "work/app/AGENTS.md");
    let kinds = layerglass_core::rules::effective_kinds(setup, project);
    let items = &kinds
        .iter()
        .find(|kind| kind.id == layerglass_core::model::KindId::ClaudeMd)
        .unwrap()
        .items;
    let candidates: Vec<_> = items.iter().filter(|item| item.file == agents).collect();
    assert_eq!(candidates.len(), 1);
    let imported = candidates[0];
    let layerglass_core::model::Detail::Memory(memory) = &imported.detail else {
        panic!("instruction");
    };
    assert!(memory.off.is_none());
    assert_eq!(
        items
            .iter()
            .filter(|item| {
                matches!(&item.detail, layerglass_core::model::Detail::Memory(memory)
            if memory.uses.iter().any(|reference| reference.item.as_ref() == Some(&imported.id)))
            })
            .count(),
        2
    );
    let shared = shared_with(report, &[], Some(&project.id));
    assert_eq!(of(&shared, ToolId::ClaudeCode, &imported.id).len(), 1);
}
