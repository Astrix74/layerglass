use super::*;
use crate::model::{Hit, KindId};
use crate::search::entries::result;
use crate::search::query::read_query;

/// Creates an item searchable by name and by the additional description `extra`.
fn item(title: &str, kind: KindId, extra: &str) -> Entry {
    let mut shown = result(Found::Item, ToolId::ClaudeCode, title);
    shown.kind = Some(kind);
    shown.item = Some(format!("i-{title}"));
    Entry {
        result: shown,
        fields: vec![(title.to_owned(), 1.0), (extra.to_owned(), 0.45)],
        in_use: true,
    }
}

/// Creates a file result searchable by filename and path.
fn file(title: &str, path: &str) -> Entry {
    let mut shown = result(Found::File, ToolId::ClaudeCode, title);
    shown.file = Some(format!("f-{title}"));
    Entry {
        result: shown,
        fields: vec![(title.to_owned(), 1.0), (path.to_owned(), 0.5)],
        in_use: true,
    }
}

fn entries() -> Vec<Entry> {
    let mut kind = result(Found::Kind, ToolId::ClaudeCode, "MCP");
    kind.kind = Some(KindId::Mcp);
    vec![
        item("general-purpose", KindId::Subagents, "the default agent"),
        item("linear", KindId::Mcp, "https://mcp.linear.app"),
        item("context7", KindId::Mcp, ""),
        item("linear", KindId::Skills, "Issue tracking"),
        item("model", KindId::Settings, "sonnet"),
        file("settings.json", "~/.claude/settings.json"),
        Entry {
            result: kind,
            fields: vec![("MCP".to_owned(), 1.0)],
            in_use: true,
        },
        Entry {
            result: result(Found::Tool, ToolId::ClaudeCode, "Claude Code"),
            fields: vec![("Claude Code".to_owned(), 1.0)],
            in_use: true,
        },
    ]
}

/// Returns the full set of scores for small fixtures to check existing spelling, ordering, and
/// matching rules.
fn rank(entries: &[Entry], query: &Query, near: Option<ToolId>) -> Vec<SearchResult> {
    let mut scored: Vec<_> = entries
        .iter()
        .filter_map(|entry| score_entry(entry, query, near, &|| false))
        .collect();
    best_first(&mut scored);
    scored
}

fn group_results(names: Vec<SearchResult>, lines: Vec<SearchResult>) -> Vec<ResultGroup> {
    let mut groups = Ranked::new();
    for result in names {
        groups.add(result);
    }
    groups.finish(lines)
}

fn titles(text: &str) -> Vec<String> {
    rank(&entries(), &read_query(text), None)
        .into_iter()
        .map(|r| format!("{:?}:{}", r.found, r.title))
        .collect()
}

/// Creates a line of file contents the core has already matched and scored.
fn line(file: &str, n: u32, text: &str) -> SearchResult {
    let mut shown = result(Found::Line, ToolId::ClaudeCode, text);
    shown.file = Some(file.to_owned());
    shown.line = Some(n);
    shown
}

#[test]
fn found_by_name_by_first_letters_and_with_a_typo() {
    assert_eq!(titles("general")[0], "Item:general-purpose");
    assert_eq!(titles("gp")[0], "Item:general-purpose");
    assert!(titles("sonet").contains(&"Item:model".to_owned()));
}

#[test]
fn scattered_letters_in_a_description_are_no_match() {
    let loose = [
        item("rename", KindId::Skills, "keep instructions true"),
        item("rust-helper", KindId::Skills, ""),
    ];
    let found: Vec<String> = rank(&loose, &read_query("rust"), None)
        .into_iter()
        .map(|r| r.title)
        .collect();
    assert_eq!(found, ["rust-helper"]);
}

#[test]
fn every_word_has_to_match() {
    assert_eq!(titles("model sonnet"), ["Item:model"]);
    assert!(titles("model zzzz").is_empty());
}

#[test]
fn a_kind_name_narrows_in_either_language() {
    assert_eq!(titles("mcp linear"), ["Item:linear"]);
    let kinds: Vec<Option<KindId>> = rank(&entries(), &read_query("技能 linear"), None)
        .into_iter()
        .map(|r| r.kind)
        .collect();
    assert_eq!(kinds, [Some(KindId::Skills)]);
}

#[test]
fn a_narrowing_word_alone_is_a_word_and_two_list_everything_there() {
    assert_eq!(titles("mcp")[0], "Kind:MCP");
    assert!(titles("mcp").contains(&"Item:linear".to_owned()));
    let mut listed = titles("claude mcp");
    listed.sort();
    assert_eq!(listed, ["Item:context7", "Item:linear"]);
}

#[test]
fn the_best_result_stands_alone_on_top() {
    let groups = group_results(rank(&entries(), &read_query("linear"), None), Vec::new());
    assert_eq!(groups[0].label, GroupLabel::Best);
    assert_eq!(groups[0].results.len(), 1);
    let kinds: Vec<Option<KindId>> = groups
        .iter()
        .flat_map(|g| &g.results)
        .map(|r| r.kind)
        .collect();
    assert_eq!(kinds, [Some(KindId::Mcp), Some(KindId::Skills)]);
}

#[test]
fn lines_in_the_users_own_files_come_first() {
    let query = read_query("rust");
    let hits = [
        TextHit {
            revision: "searched-version".to_owned(),
            file: "cache".to_owned(),
            line: 1,
            text: "use rust".to_owned(),
        },
        TextHit {
            revision: "searched-version".to_owned(),
            file: "mine".to_owned(),
            line: 1,
            text: "use rust".to_owned(),
        },
    ];
    let results = line_results(
        &hits,
        &query,
        |hit| Some(line(&hit.file, hit.line, &hit.text)),
        |file| file == "mine",
        &|| false,
    );
    let files: Vec<Option<String>> = results.into_iter().map(|r| r.file).collect();
    assert_eq!(files, [Some("mine".to_owned()), Some("cache".to_owned())]);
}

#[test]
fn a_line_stays_when_a_word_was_cut_off_with_the_rest_of_a_long_line() {
    let hits = [TextHit {
        revision: "searched-version".to_owned(),
        file: "long".to_owned(),
        line: 1,
        text: "only foo shows here".to_owned(),
    }];
    let results = line_results(
        &hits,
        &read_query("foo bar"),
        |hit| Some(line(&hit.file, hit.line, &hit.text)),
        |_| false,
        &|| false,
    );
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].hits, [Hit { start: 5, end: 8 }]);
}

#[test]
fn a_file_found_itself_shows_one_of_its_lines_and_another_file_shows_more() {
    let lines: Vec<SearchResult> = [
        ("f-settings.json", 1),
        ("f-settings.json", 2),
        ("other", 1),
        ("other", 2),
    ]
    .into_iter()
    .map(|(file, n)| {
        let mut found = line(file, n, "settings");
        found.score = 0.3;
        found
    })
    .collect();
    let shown: Vec<SearchResult> =
        group_results(rank(&entries(), &read_query("settings"), None), lines)
            .into_iter()
            .flat_map(|g| g.results)
            .collect();
    let lines_of = |file: &str| {
        shown
            .iter()
            .filter(|r| r.found == Found::Line && r.file.as_deref() == Some(file))
            .count()
    };
    assert_eq!(lines_of("f-settings.json"), 1);
    assert_eq!(lines_of("other"), 2);
}

#[test]
fn many_tied_candidates_keep_source_order_and_an_unshown_file_still_limits_line_duplicates() {
    let mut names = vec![result(Found::Project, ToolId::Codex, "first")];
    for found in [Found::Item, Found::File, Found::Project] {
        for index in 0..50 {
            let mut scored = result(found, ToolId::Codex, &format!("entry-{index}"));
            if found == Found::File {
                scored.file = Some(scored.title.clone());
            }
            names.push(scored);
        }
    }
    for result in &mut names {
        result.score = 1.0;
    }
    let groups = group_results(
        names,
        vec![
            line("entry-49", 1, "matched"),
            line("entry-49", 2, "matched"),
        ],
    );
    assert_eq!(groups[0].results[0].title, "first");
    for (label, size) in [
        (GroupLabel::Project, 4),
        (GroupLabel::Item, 8),
        (GroupLabel::File, 5),
    ] {
        let group = groups.iter().find(|group| group.label == label).unwrap();
        assert_eq!(group.results.len(), size);
        assert!(
            group
                .results
                .iter()
                .enumerate()
                .all(|(index, result)| result.title == format!("entry-{index}"))
        );
    }
    let lines = &groups
        .iter()
        .find(|group| group.label == GroupLabel::Line)
        .unwrap()
        .results;
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].line, Some(1));
}
