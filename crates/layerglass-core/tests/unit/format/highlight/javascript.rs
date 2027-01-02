use crate::format::highlight::tests::{assert_every_prefix_well_formed, colours};
use crate::format::highlight::tokens;
use crate::model::Lang;
use crate::model::TokenKind as K;

#[test]
fn comments_strings_numbers_and_keywords_get_their_colour() {
    let text = "#!/usr/bin/env node\n// line\nconst n = 0x1F + 1_000n + .5e-3; /* block */\nreturn 'a' + \"b\" + undefined;";
    assert_eq!(
        colours(Lang::Javascript, text),
        [
            (1, "#!/usr/bin/env node", K::Comment),
            (2, "// line", K::Comment),
            (3, "const", K::Keyword),
            (3, "0x1F", K::Number),
            (3, "1_000n", K::Number),
            (3, ".5e-3", K::Number),
            (3, "/* block */", K::Comment),
            (4, "return", K::Keyword),
            (4, "'a'", K::String),
            (4, "\"b\"", K::String),
            (4, "undefined", K::Keyword),
        ]
    );
}

#[test]
fn template_literals_colour_their_text_but_not_the_code_inside() {
    let text = "let s = `a ${x + `in ${y}`} b`;\nlet t = `two\nlines`;";
    assert_eq!(
        colours(Lang::Javascript, text),
        [
            (1, "let", K::Keyword),
            (1, "`a ", K::String),
            (1, "`in ", K::String),
            (1, "`", K::String),
            (1, " b`", K::String),
            (2, "let", K::Keyword),
            (2, "`two", K::String),
            (3, "lines`", K::String),
        ]
    );
}

#[test]
fn property_names_and_object_keys_are_keys_but_spreads_and_case_labels_are_not() {
    let text =
        "const o = { name: 'x', opt?: 1, ...rest };\no.name?.trim();\nswitch (a) { case b: break }";
    assert_eq!(
        colours(Lang::Javascript, text),
        [
            (1, "const", K::Keyword),
            (1, "name", K::Key),
            (1, "'x'", K::String),
            (1, "opt", K::Key),
            (1, "1", K::Number),
            (2, "name", K::Key),
            (2, "trim", K::Key),
            (3, "switch", K::Keyword),
            (3, "case", K::Keyword),
            (3, "break", K::Keyword),
        ]
    );
}

#[test]
fn object_keys_on_their_own_lines_are_keys() {
    let text = "interface A {\n  id: string\n  label?: string\n}";
    assert_eq!(
        colours(Lang::Javascript, text),
        [
            (1, "interface", K::Keyword),
            (2, "id", K::Key),
            (3, "label", K::Key),
        ]
    );
}

#[test]
fn a_regular_expression_hides_its_quotes_and_slashes_but_division_does_not() {
    let text = "s.replace(/[\"/]/g, '') // c\nconst r = a / b / 2;";
    assert_eq!(
        colours(Lang::Javascript, text),
        [
            (1, "replace", K::Key),
            (1, "''", K::String),
            (1, "// c", K::Comment),
            (2, "const", K::Keyword),
            (2, "2", K::Number),
        ]
    );
}

#[test]
fn an_unclosed_block_comment_runs_to_the_end_and_an_unclosed_string_to_the_line_end() {
    let text = "a = 'open\nb = 1 /* open\nstill";
    assert_eq!(
        colours(Lang::Javascript, text),
        [
            (1, "'open", K::String),
            (2, "1", K::Number),
            (2, "/* open", K::Comment),
            (3, "still", K::Comment),
        ]
    );
}

#[test]
fn columns_after_chinese_text_and_emoji_count_utf16_units_not_bytes() {
    let at: Vec<(u32, u32, K)> = tokens(Lang::Javascript, "名字😀 = \"值\"; // 注")
        .into_iter()
        .map(|t| (t.start, t.end, t.kind))
        .collect();
    assert_eq!(at, [(7, 10, K::String), (12, 16, K::Comment)]);
}

#[test]
fn half_written_javascript_never_breaks_the_lexer() {
    assert_every_prefix_well_formed(
        Lang::Javascript,
        "#!/usr/bin/env node\nconst a = { b: `x ${c({ d: '}' })} 😀`, e: /[/]\\//g };\nx = y / 2 /* 注\n释 */ + 'é\\'' // end",
    );
}
