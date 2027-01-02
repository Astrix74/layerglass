use crate::format::highlight::tests::{assert_every_prefix_well_formed, colours};
use crate::format::highlight::tokens;
use crate::model::Lang;
use crate::model::TokenKind as K;

#[test]
fn comments_strings_numbers_and_keywords_get_their_colour() {
    let text = "def f(x=None):  # doc\n    return rb'\\d' + F\"{x}\" + 1_000j + 0xFF + True";
    assert_eq!(
        colours(Lang::Python, text),
        [
            (1, "def", K::Keyword),
            (1, "None", K::Keyword),
            (1, "# doc", K::Comment),
            (2, "return", K::Keyword),
            (2, "rb'\\d'", K::String),
            (2, "F\"{x}\"", K::String),
            (2, "1_000j", K::Number),
            (2, "0xFF", K::Number),
            (2, "True", K::Keyword),
        ]
    );
}

#[test]
fn a_triple_quoted_string_is_coloured_on_every_line_and_hides_hashes() {
    let text = "s = \"\"\"one\n# not a comment\n\"\"\"\nx = 'a#b'";
    assert_eq!(
        colours(Lang::Python, text),
        [
            (1, "\"\"\"one", K::String),
            (2, "# not a comment", K::String),
            (3, "\"\"\"", K::String),
            (4, "'a#b'", K::String),
        ]
    );
}

#[test]
fn attribute_names_are_keys_and_soft_keywords_are_left_alone() {
    let text = "import os\nmatch = os.path.match(p)";
    assert_eq!(
        colours(Lang::Python, text),
        [
            (1, "import", K::Keyword),
            (2, "path", K::Key),
            (2, "match", K::Key),
        ]
    );
}

#[test]
fn an_unclosed_string_ends_at_the_line_unless_a_backslash_continues_it() {
    let text = "x = 'open\ny = \"a\\\nb\" + 2";
    assert_eq!(
        colours(Lang::Python, text),
        [
            (1, "'open", K::String),
            (2, "\"a\\", K::String),
            (3, "b\"", K::String),
            (3, "2", K::Number),
        ]
    );
}

#[test]
fn columns_after_chinese_text_and_emoji_count_utf16_units_not_bytes() {
    let at: Vec<(u32, u32, K)> = tokens(Lang::Python, "名字😀 = \"值\"  # 注释")
        .into_iter()
        .map(|t| (t.start, t.end, t.kind))
        .collect();
    assert_eq!(at, [(7, 10, K::String), (12, 16, K::Comment)]);
}

#[test]
fn half_written_python_never_breaks_the_lexer() {
    assert_every_prefix_well_formed(
        Lang::Python,
        "@dec\nclass A:\n    '''doc 名字\n    😀'''\n    def f(self):  # c\n        return f'{self.x!r}' + br\"\\\"\" + .5e-3",
    );
}
