use crate::format::highlight::tests::{assert_every_prefix_well_formed, colours};
use crate::format::highlight::tokens;
use crate::model::Lang;
use crate::model::TokenKind as K;

#[test]
fn a_string_followed_by_a_colon_is_a_key_and_other_strings_are_strings() {
    let text = "{\n  \"model\": \"opus\",\n  \"list\": [\"a\", 1.5e-3, -2, true, false, null]\n}";
    assert_eq!(
        colours(Lang::Json, text),
        [
            (2, "\"model\"", K::Key),
            (2, "\"opus\"", K::String),
            (3, "\"list\"", K::Key),
            (3, "\"a\"", K::String),
            (3, "1.5e-3", K::Number),
            (3, "-2", K::Number),
            (3, "true", K::Keyword),
            (3, "false", K::Keyword),
            (3, "null", K::Keyword),
        ]
    );
}

#[test]
fn an_escaped_quote_keeps_the_string_open_and_an_unclosed_string_ends_at_the_line() {
    let text = "{\"a\": \"say \\\"hi\\\"\", \"b\": \"open\n\"c\": 1}";
    assert_eq!(
        colours(Lang::Json, text),
        [
            (1, "\"a\"", K::Key),
            (1, "\"say \\\"hi\\\"\"", K::String),
            (1, "\"b\"", K::Key),
            (1, "\"open", K::String),
            (2, "\"c\"", K::Key),
            (2, "1", K::Number),
        ]
    );
}

#[test]
fn slashes_inside_a_string_are_not_a_comment_but_jsonc_comments_are() {
    let text = "{\n  // line\n  \"url\": \"https://a.dev\", /* two\n  lines */ \"n\": 0\n}";
    assert_eq!(
        colours(Lang::Json, text),
        [
            (2, "// line", K::Comment),
            (3, "\"url\"", K::Key),
            (3, "\"https://a.dev\"", K::String),
            (3, "/* two", K::Comment),
            (4, "  lines */", K::Comment),
            (4, "\"n\"", K::Key),
            (4, "0", K::Number),
        ]
    );
}

#[test]
fn columns_after_chinese_text_and_emoji_count_utf16_units_not_bytes() {
    let text = "{\"名字\": \"值😀\", \"n\": 1}";
    let at: Vec<(u32, u32, K)> = tokens(Lang::Json, text)
        .into_iter()
        .map(|t| (t.start, t.end, t.kind))
        .collect();
    // In bytes, the key would end at offset 9 and the number would start at offset 27.
    assert_eq!(
        at,
        [
            (1, 5, K::Key),
            (7, 12, K::String),
            (14, 17, K::Key),
            (19, 20, K::Number)
        ]
    );
}

#[test]
fn words_that_are_not_json_literals_get_no_colour() {
    assert_eq!(
        colours(Lang::Json, "{\"a\": NaN, \"b\": undefined}"),
        [(1, "\"a\"", K::Key), (1, "\"b\"", K::Key)]
    );
}

#[test]
fn half_written_json_never_breaks_the_lexer() {
    assert_every_prefix_well_formed(
        Lang::Json,
        "{\"a\": \"x\\\"y\", \"名\": [1, -2.5e+3, true, null],\n /* c */ \"b\": {\"c\": \"😀\"}} // end",
    );
}

#[test]
fn json5_colours_original_tokens() {
    let raw = "{名 /*t*/: 'x', $k:[+.5,-0x12,NaN,+Infinity,1.e2]}";
    assert_eq!(
        colours(Lang::Json5, raw),
        [
            (1, "名", K::Key),
            (1, "/*t*/", K::Comment),
            (1, "'x'", K::String),
            (1, "$k", K::Key),
            (1, "+.5", K::Number),
            (1, "-0x12", K::Number),
            (1, "NaN", K::Number),
            (1, "+Infinity", K::Number),
            (1, "1.e2", K::Number)
        ]
    );
    assert_every_prefix_well_formed(Lang::Json5, raw);
}
