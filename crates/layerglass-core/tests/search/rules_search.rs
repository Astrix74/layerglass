//! Tests query parsing, body matching, scoring, and grouping end to end in a temporary home folder.
//! Checks bilingual descriptions, display language, and which page each matching line belongs to.
#![allow(clippy::disallowed_methods)] // Writes fixtures only in temporary directories.

use crate::fixtures::Fixture;
use layerglass_core::model::declaration::State;
use layerglass_core::model::{Detail, Found, Hit, KindId, Language, SearchResult, ToolId};
use layerglass_core::search::{file_search_setups, read_query, search};
use layerglass_core::{Scan, scan};

/// Creates a Claude Code home folder with an instruction file, settings, a skill, and a
/// project-local CLAUDE.md.
fn home() -> Fixture {
    let f = Fixture::new();
    f.home(".claude/CLAUDE.md", "# Me\n\nAlways use rust here.\n");
    f.home(".claude/settings.json", r#"{ "model": "opus" }"#);
    f.home(
        ".claude/skills/rust-helper/SKILL.md",
        "---\nname: rust-helper\ndescription: Helps with Rust\n---\n",
    );
    let app = f.path("work/app");
    f.home("work/app/CLAUDE.md", "use rust in the app\n");
    f.home(
        ".claude.json",
        &format!(
            r#"{{ "projects": {{ "{}": {{ "lastSessionId": "s" }} }} }}"#,
            app.display()
        ),
    );
    f
}

/// Runs a full search within the scope visible on the initial scan, including matching lines the
/// core finds in files.
fn find(s: &Scan, text: &str, language: Language) -> Vec<SearchResult> {
    let query = read_query(text);
    let report = s.report();
    let hits = s
        .search_text_until(
            &file_search_setups(report, &[], &query),
            &query.file_words,
            None,
            || false,
        )
        .hits;
    search(report, &[], &query, &hits, None, language)
        .into_iter()
        .flat_map(|group| group.results)
        .collect()
}

#[test]
fn kind_titles_use_the_instruction_file_of_each_tool() {
    let f = home();
    f.home(".codex/config.toml", "");
    f.home(".gemini/antigravity-cli/settings.json", "{}");
    let s = scan(&f.roots);
    let ag = ToolId::try_from("antigravityCli".to_owned()).unwrap();
    for (tool, title) in [(ToolId::Codex, "AGENTS.md"), (ag, "GEMINI.md")] {
        let kinds = find(&s, "指令", Language::En);
        let result = kinds
            .iter()
            .find(|r| {
                r.found == Found::Kind
                    && r.tool == tool
                    && r.kind == Some(KindId::CodexInstructions)
            })
            .unwrap();
        assert_eq!(result.title, title);
    }
}

#[test]
fn a_tools_own_kind_name_narrows_the_query() {
    let q = read_query("GEMINI.md policy");
    assert_eq!(q.kinds, [KindId::CodexInstructions]);
    assert_eq!(q.terms, ["policy"]);
    assert!(q.file_words.is_empty());
    assert!(read_query("Agent Skills").kinds.is_empty());
    assert_eq!(read_query("Agent Skills deploy").kinds, [KindId::Skills]);
    for name in [
        "子智能体",
        "Agents and Subagents",
        "Agent 与 subagent",
        "Custom agents",
    ] {
        let q = read_query(&format!("{name} review"));
        assert_eq!(q.kinds, [KindId::Subagents], "{name}");
        assert_eq!(q.terms, ["review"]);
    }
}

#[test]
fn items_kinds_and_projects_are_found_and_kinds_show_in_the_screens_language() {
    let f = home();
    let s = scan(&f.roots);
    let skill = &find(&s, "rust-helper", Language::En)[0];
    assert_eq!(
        (skill.found, skill.kind, skill.title.as_str()),
        (Found::Item, Some(KindId::Skills), "rust-helper")
    );
    assert_eq!(skill.hits, [Hit { start: 0, end: 11 }]);
    let kind = |results: Vec<SearchResult>| {
        results
            .into_iter()
            .find(|r| r.found == Found::Kind && r.kind == Some(KindId::Subagents))
            .expect("the subagents tab")
    };
    let zh = kind(find(&s, "子代理", Language::Zh));
    assert_eq!(zh.title, "子代理");
    assert_eq!(zh.hits, [Hit { start: 0, end: 3 }]);
    // Searching by Chinese name in the English interface should find the same kind and still
    // display its English name.
    let en = kind(find(&s, "子代理", Language::En));
    assert_eq!(en.title, "Subagents");
    assert!(en.hits.is_empty());
    assert!(
        find(&s, "app", Language::En)
            .iter()
            .any(|r| r.found == Found::Project && r.title == "app")
    );
}

/// Among items with the same name, the one confirmed in use ranks first. Overridden and disabled
/// items follow.
#[test]
fn of_several_items_with_one_name_the_one_in_use_comes_first() {
    let f = Fixture::new();
    // OpenCode uses the copy in its own directory and overrides the copy in the compatibility
    // directory.
    f.home(
        ".agents/skills/lint/SKILL.md",
        "---\nname: lint\ndescription: The older copy.\n---\n",
    );
    f.home(
        ".config/opencode/skills/lint/SKILL.md",
        "---\nname: lint\ndescription: Checks the code style.\n---\n",
    );
    f.home(
        ".config/opencode/opencode.json",
        r#"{ "mcp": { "lint": { "type": "local", "command": ["lint-server"], "enabled": false } } }"#,
    );
    let s = scan(&f.roots);
    let report = s.report();
    let states: Vec<State> = find(&s, "lint", Language::En)
        .into_iter()
        .filter(|r| r.found == Found::Item)
        .map(|r| {
            let item = report
                .tools
                .iter()
                .flat_map(|tool| &tool.setups)
                .flat_map(|setup| &setup.kinds)
                .flat_map(|kind| &kind.items)
                .find(|item| Some(&item.id) == r.item.as_ref())
                .expect("every result leads to an item");
            let Detail::Declaration(fact) = &item.detail else {
                panic!("OpenCode items are declarations");
            };
            fact.state
        })
        .collect();
    assert_eq!(states.len(), 3, "{states:?}");
    assert_eq!(states[0], State::Selected, "{states:?}");
    assert!(
        states[1..].iter().all(|state| *state != State::Selected),
        "{states:?}"
    );
}

#[test]
fn a_settings_key_is_found_by_its_docs_sentence_in_both_languages() {
    let f = home();
    let s = scan(&f.roots);
    let is_model = |r: &SearchResult| r.found == Found::Item && r.title == "model";
    assert!(find(&s, "starts with", Language::En).iter().any(is_model));
    assert!(
        find(&s, "启动时使用的模型", Language::Zh)
            .iter()
            .any(is_model)
    );
}

#[test]
fn the_tool_filter_keeps_a_skill_with_a_typo_in_its_compound_name() {
    let f = home();
    f.home(".codex/config.toml", "model = \"gpt\"\n");
    f.home(
        ".agents/skills/ego-browser/SKILL.md",
        "---\nname: ego-browser\ndescription: Browse local pages\n---\n",
    );
    let s = scan(&f.roots);
    for query in [
        "ego-browser",
        "ego-browsr",
        "ego-browzer",
        "codex ego-browzer",
        "eb",
    ] {
        assert!(
            find(&s, query, Language::En)
                .iter()
                .any(|r| r.tool == ToolId::Codex
                    && r.found == Found::Item
                    && r.title == "ego-browser"),
            "{query}"
        );
    }
}

#[test]
fn a_shared_instruction_line_opens_with_the_tool_named_in_the_query() {
    let f = home();
    f.home("work/app/CLAUDE.md", "@AGENTS.md");
    f.home("work/app/AGENTS.md", "uniqueguidance");
    f.home(
        ".codex/config.toml",
        &format!(
            "[projects.'{}']\ntrust_level='trusted'",
            f.path("work/app").display()
        ),
    );
    let s = scan(&f.roots);
    for (word, tool) in [("codex", ToolId::Codex), ("claude", ToolId::ClaudeCode)] {
        let lines: Vec<_> = find(&s, &format!("{word} uniqueguidance"), Language::En)
            .into_iter()
            .filter(|r| r.found == Found::Line)
            .collect();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].tool, tool);
        assert_eq!(
            lines[0].project.as_ref(),
            Some(&s.report().tools[0].setups[0].projects[0].id)
        );
    }
}

#[test]
fn a_line_found_in_a_file_goes_on_the_page_that_reads_the_file() {
    let f = home();
    let s = scan(&f.roots);
    let project = s.report().tools[0].setups[0].projects[0].id.clone();
    let lines: Vec<(Option<String>, Option<u32>, String)> = find(&s, "use rust", Language::En)
        .into_iter()
        .filter(|r| r.found == Found::Line)
        .map(|r| (r.project, r.line, r.title))
        .collect();
    assert!(lines.contains(&(None, Some(3), "Always use rust here.".to_owned())));
    assert!(lines.contains(&(Some(project), Some(1), "use rust in the app".to_owned())));
}

#[test]
fn a_tools_name_picks_whose_files_are_searched() {
    let f = home();
    let s = scan(&f.roots);
    let report = s.report();
    let claude = report.tools[0].setups[0].id.clone();
    assert_eq!(report.tools[0].id, ToolId::ClaudeCode);
    assert_eq!(
        file_search_setups(report, &[], &read_query("claude rust")),
        [claude]
    );
    // The fixture has no Codex installation or configuration, so it has no searchable Codex
    // settings.
    assert!(file_search_setups(report, &[], &read_query("codex rust")).is_empty());
    // An empty query should return no results.
    assert!(search(report, &[], &read_query("  "), &[], None, Language::En).is_empty());
}

#[test]
fn a_line_found_at_the_start_of_a_file_loses_its_byte_order_mark() {
    let f = Fixture::new();
    f.home(".claude/CLAUDE.md", "\u{FEFF}rust rules\n");
    let s = scan(&f.roots);
    let line = find(&s, "rust", Language::En)
        .into_iter()
        .find(|r| r.found == Found::Line)
        .expect("the first line");
    assert_eq!(line.title, "rust rules");
    assert_eq!(line.hits, [Hit { start: 0, end: 4 }]);
}

#[test]
fn full_width_letters_in_a_file_are_found_by_half_width_ones_and_the_other_way_round() {
    let f = home();
    f.home(
        ".claude/CLAUDE.md",
        "# Me\n\nAsk the ｇａｔｅｗａｙ first.\nThen the router.\n",
    );
    let s = scan(&f.roots);
    let lines = |text: &str| {
        find(&s, text, Language::Zh)
            .into_iter()
            .filter(|r| r.found == Found::Line)
            .map(|r| r.title)
            .collect::<Vec<_>>()
    };
    // A query with half-width letters should match full-width letters in the text.
    assert_eq!(lines("gateway"), ["Ask the ｇａｔｅｗａｙ first."]);
    // Full-width letters from a Chinese input method should match half-width text in the file.
    assert_eq!(lines("ｒｏｕｔｅｒ"), ["Then the router."]);
}

#[test]
fn the_piece_cut_from_a_long_line_holds_the_word_even_after_letters_that_grow_in_lower_case() {
    let f = home();
    // Lowercasing İ produces two code points. Repeat it 120 times before the target word to check
    // that the excerpt still lines up with the original text.
    let line = format!("{} needle {}", "İ".repeat(120), "x".repeat(300));
    f.home(".claude/CLAUDE.md", &format!("# Me\n\n{line}\n"));
    let s = scan(&f.roots);
    let found: Vec<String> = find(&s, "needle", Language::Zh)
        .into_iter()
        .filter(|r| r.found == Found::Line)
        .map(|r| r.title)
        .collect();
    assert_eq!(found.len(), 1);
    assert!(found[0].contains("needle"), "{}", found[0]);
}

#[test]
fn trust_allows_navigation_without_history_but_an_untrusted_record_does_not() {
    for trusted in [true, false] {
        let f = home();
        f.home("work/idle/CLAUDE.md", "only-in-the-idle-folder\n");
        f.home(
            ".claude.json",
            &serde_json::json!({"projects":{
                f.path("work/app").to_str().unwrap(): {"lastSessionId":"s"},
                f.path("work/idle").to_str().unwrap(): {"hasTrustDialogAccepted":trusted}
            }})
            .to_string(),
        );
        let s = scan(&f.roots);
        assert!(
            find(&s, "app", Language::En)
                .iter()
                .any(|r| r.found == Found::Project && r.title == "app")
        );
        assert_eq!(
            find(&s, "idle", Language::En)
                .iter()
                .any(|r| r.found == Found::Project && r.title == "idle"),
            trusted
        );
        assert_eq!(
            find(&s, "only-in-the-idle-folder", Language::En)
                .iter()
                .any(|r| r.project.is_some()),
            trusted
        );
    }
}
