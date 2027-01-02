use crate::format::highlight::tests::{assert_every_prefix_well_formed, colours};
use crate::format::highlight::tokens;
use crate::model::Lang;
use crate::model::TokenKind as K;

#[test]
fn keys_values_and_comments_get_their_colour_by_the_yaml_1_2_core_schema() {
    let text = "name: my-skill # the name\ncount: 3\nratio: -1.5e3\nok: true\nnothing: ~\nversion: 1.2.3\nwhen: 12:30\nenabled: yes";
    assert_eq!(
        colours(Lang::Yaml, text),
        [
            (1, "name", K::Key),
            (1, "my-skill", K::String),
            (1, "# the name", K::Comment),
            (2, "count", K::Key),
            (2, "3", K::Number),
            (3, "ratio", K::Key),
            (3, "-1.5e3", K::Number),
            (4, "ok", K::Key),
            (4, "true", K::Keyword),
            (5, "nothing", K::Key),
            (5, "~", K::Keyword),
            (6, "version", K::Key),
            (6, "1.2.3", K::String),
            (7, "when", K::Key),
            (7, "12:30", K::String),
            (8, "enabled", K::Key),
            (8, "yes", K::String),
        ]
    );
}

#[test]
fn keys_after_a_dash_and_in_nested_mappings_are_keys() {
    let text = "hooks:\n  PreToolUse:\n    - matcher: \"Bash\"\n      hooks:\n        - type: command\n    - plain item: with a colon\n    - just text";
    assert_eq!(
        colours(Lang::Yaml, text),
        [
            (1, "hooks", K::Key),
            (2, "PreToolUse", K::Key),
            (3, "matcher", K::Key),
            (3, "\"Bash\"", K::String),
            (4, "hooks", K::Key),
            (5, "type", K::Key),
            (5, "command", K::String),
            (6, "plain item", K::Key),
            (6, "with a colon", K::String),
            (7, "just text", K::String),
        ]
    );
}

#[test]
fn a_hash_inside_quotes_or_a_word_is_not_a_comment_and_quoted_keys_are_keys() {
    let text = "\"a b\": 'it''s # here' # comment\nurl: http://x.dev/#top";
    assert_eq!(
        colours(Lang::Yaml, text),
        [
            (1, "\"a b\"", K::Key),
            (1, "'it''s # here'", K::String),
            (1, "# comment", K::Comment),
            (2, "url", K::Key),
            (2, "http://x.dev/#top", K::String),
        ]
    );
}

#[test]
fn document_markers_and_directives_are_comments_and_flow_collections_have_keys() {
    let text = "%YAML 1.2\n---\ntools: [Read, \"Grep\", 2]\nmap: {a: 1, b: x, \"c\":true}\n...";
    assert_eq!(
        colours(Lang::Yaml, text),
        [
            (1, "%YAML 1.2", K::Comment),
            (2, "---", K::Comment),
            (3, "tools", K::Key),
            (3, "Read", K::String),
            (3, "\"Grep\"", K::String),
            (3, "2", K::Number),
            (4, "map", K::Key),
            (4, "a", K::Key),
            (4, "1", K::Number),
            (4, "b", K::Key),
            (4, "x", K::String),
            (4, "\"c\"", K::Key),
            (4, "true", K::Keyword),
            (5, "...", K::Comment),
        ]
    );
}

#[test]
fn a_block_scalar_is_text_until_a_line_is_indented_no_deeper_than_its_key() {
    let text = "description: |\n  Use when: the user asks\n  # not a comment\n\n  more\nnext: 1\nlist:\n  - >-\n    folded\n  - x";
    assert_eq!(
        colours(Lang::Yaml, text),
        [
            (1, "description", K::Key),
            (1, "|", K::String),
            (2, "Use when: the user asks", K::String),
            (3, "# not a comment", K::String),
            (5, "more", K::String),
            (6, "next", K::Key),
            (6, "1", K::Number),
            (7, "list", K::Key),
            (8, ">-", K::String),
            (9, "folded", K::String),
            (10, "x", K::String),
        ]
    );
}

#[test]
fn an_unclosed_quote_stops_at_the_next_line_that_is_not_indented_deeper() {
    let text = "a: \"open\n  still open\"\nb: 'x\nc: 1";
    assert_eq!(
        colours(Lang::Yaml, text),
        [
            (1, "a", K::Key),
            (1, "\"open", K::String),
            (2, "  still open\"", K::String),
            (3, "b", K::Key),
            (3, "'x", K::String),
            (4, "c", K::Key),
            (4, "1", K::Number),
        ]
    );
}

#[test]
fn anchors_aliases_and_tags_are_skipped_but_what_they_label_is_coloured() {
    let text = "base: &b\n  x: 1\nuse: *b\n<<: *b\ntyped: !!str 12";
    assert_eq!(
        colours(Lang::Yaml, text),
        [
            (1, "base", K::Key),
            (2, "x", K::Key),
            (2, "1", K::Number),
            (3, "use", K::Key),
            (4, "<<", K::Key),
            (5, "typed", K::Key),
            (5, "12", K::Number),
        ]
    );
}

#[test]
fn columns_after_chinese_text_and_emoji_count_utf16_units_not_bytes() {
    let at: Vec<(u32, u32, K)> = tokens(Lang::Yaml, "名字: 值😀 # 注释")
        .into_iter()
        .map(|t| (t.start, t.end, t.kind))
        .collect();
    assert_eq!(at, [(0, 2, K::Key), (4, 7, K::String), (8, 12, K::Comment)]);
}

#[test]
fn half_written_yaml_never_breaks_the_lexer() {
    assert_every_prefix_well_formed(
        Lang::Yaml,
        "---\na: \"x\\\"y\n  z\" # c\n- b: 'it''s'\n  c: |-\n    名字 # 😀\nd: [1, {e: f}, \"g\":h]\n? k\n: v\n...",
    );
}
