use super::*;

fn match_text(query: &str, raw: &str, loose: bool) -> Option<Match> {
    match_until(query, raw, loose, &|| false)
}

fn edits_apart(a: &[char], b: &[char], max: usize) -> usize {
    edits_until(a, b, max, &|| false)
}

#[test]
fn a_superseded_query_stops_inside_a_single_long_field() {
    use std::cell::Cell;
    let original = "a".repeat(2 * CANCELLATION_INTERVAL) + "needle";
    let probes = Cell::new(0);
    assert!(
        match_until("needle", &original, true, &|| {
            probes.set(probes.get() + 1);
            probes.get() == 2
        })
        .is_none()
    );
    assert_eq!(probes.get(), 2);
}

/// Scores how well the user's query matches the text. Returns zero for no match.
fn score(query: &str, text: &str) -> f64 {
    match_text(&normalized(query), text, true).map_or(0.0, |m| m.score)
}

#[test]
fn whole_beats_start_beats_word_start_beats_anywhere() {
    let whole = score("model", "model");
    let start = score("model", "modelOverrides");
    let word_start = score("model", "fast-model");
    let inside = score("odel", "fast-model");
    assert!(whole > start && start > word_start && word_start > inside && inside > 0.0);
}

#[test]
fn a_word_is_found_by_its_first_letters() {
    let gp = match_text("gp", "general-purpose", true).expect("initials");
    assert_eq!(gp.hits, [(0, 1), (8, 9)]);
    assert!(score("cm", "CLAUDE.md") > 0.0);
    assert_eq!(score("gp", "ego-browser"), 0.0);
}

#[test]
fn longer_words_forgive_wrong_letters_and_short_ones_dont() {
    assert!(score("playwrite", "playwright") > 0.0);
    assert!(score("modle", "model") > 0.0);
    assert_eq!(score("mdl", "hello"), 0.0);
    assert_eq!(score("xyzw", "model"), 0.0);
}

#[test]
fn swaps_and_length_changes_can_reach_either_edge_of_the_typo_limit() {
    for (left, right, distance) in [
        ("", "", 0),
        ("ab", "", 2),
        ("ab", "ba", 1),
        ("ab-cdef", "xba-cdef", 2),
        ("abcdef", "bacdfe", 2),
        ("abcd", "dcba", 3),
    ] {
        let a: Vec<_> = left.chars().collect();
        let b: Vec<_> = right.chars().collect();
        for limit in 0..=2 {
            let expected = distance.min(limit + 1);
            assert_eq!(
                edits_apart(&a, &b, limit),
                expected,
                "{left}/{right}/{limit}"
            );
            assert_eq!(
                edits_apart(&b, &a, limit),
                expected,
                "{right}/{left}/{limit}"
            );
        }
    }
}

#[test]
fn chinese_is_found_only_in_full() {
    assert!(score("工作流", "动态工作流") > 0.0);
    assert_eq!(score("工流", "动态工作流"), 0.0);
}

#[test]
fn a_typo_in_a_hyphenated_name_marks_the_name_and_keeps_exact_matches_first() {
    let found = match_text("ego-browzer", "ego-browser", true).unwrap();
    assert_eq!(found.hits, [(0, 11)]);
    assert!(score("ego-browser", "ego-browser") > found.score);
    assert_eq!(score("ego-xxxxxxx", "ego-browser"), 0.0);
    assert!(match_text("ego-browzer", "/tools/ego-browser/readme", false).is_none());
}

#[test]
fn the_hit_marks_where_the_word_is() {
    let m = match_text("sonnet", "use Sonnet here", true).expect("found");
    assert_eq!(m.hits, [(4, 10)]);
}

#[test]
fn the_hit_marks_the_text_as_written_after_wide_characters() {
    let text = "注意……运行 Cargo";
    let m = match_text(&normalized("cargo"), text, true).expect("found");
    let (start, end) = m.hits[0];
    let found: String = text.chars().skip(start).take(end - start).collect();
    assert_eq!(found, "Cargo");
    assert_eq!(normalized("ＡＢＣ１"), "abc1");
}

#[test]
fn first_letters_in_a_path_count_only_when_asked() {
    assert!(score("cm", "~/.claude/rules/notes.md") > 0.0);
    assert!(match_text("cm", "~/.claude/rules/notes.md", false).is_none());
}

#[test]
fn a_word_start_inside_a_camel_case_name_counts_more() {
    assert!(score("overrides", "modelOverrides") > score("verrides", "modelOverrides"));
}

#[test]
fn hits_are_counted_in_utf16_for_the_app() {
    // The emoji occupies two UTF-16 code units, so rust should start at offset 3.
    let text = "🦀 rust";
    let m = match_text("rust", text, true).expect("found");
    assert_eq!(m.hits, [(2, 6)]);
    assert_eq!(utf16_hits(text, &m.hits), [Hit { start: 3, end: 7 }]);
}

#[test]
fn whitespace_is_what_javascript_calls_whitespace() {
    assert!(is_space('\u{FEFF}') && is_space(' ') && is_space('\u{3000}'));
    assert!(!is_space('\u{85}'));
    // A character immediately after a byte order mark still starts a word.
    let m = match_text("rust", "\u{FEFF}rust rules", true).expect("found");
    assert_eq!(m.hits, [(1, 5)]);
    assert!(m.score > INSIDE);
}
