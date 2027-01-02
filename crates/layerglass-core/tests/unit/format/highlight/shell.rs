use crate::format::highlight::tests::{assert_every_prefix_well_formed, colours};
use crate::format::highlight::tokens;
use crate::model::Lang;
use crate::model::TokenKind as K;

#[test]
fn comments_strings_keywords_and_numbers_get_their_colour() {
    let text =
        "#!/bin/bash\nif [ -f \"$HOME/.x\" ]; then # check\n  echo 'single' $'tab\\t' 42\nfi";
    assert_eq!(
        colours(Lang::Shell, text),
        [
            (1, "#!/bin/bash", K::Comment),
            (2, "if", K::Keyword),
            (2, "\"$HOME/.x\"", K::String),
            (2, "then", K::Keyword),
            (2, "# check", K::Comment),
            (3, "'single'", K::String),
            (3, "'tab\\t'", K::String),
            (3, "42", K::Number),
            (4, "fi", K::Keyword),
        ]
    );
}

#[test]
fn a_hash_inside_a_word_or_an_expansion_is_not_a_comment() {
    assert_eq!(
        colours(Lang::Shell, "echo ${#arr[@]} $# a#b \"#q\" # real"),
        [(1, "\"#q\"", K::String), (1, "# real", K::Comment)]
    );
}

#[test]
fn a_keyword_inside_a_longer_word_or_after_a_dollar_is_not_a_keyword() {
    assert_eq!(
        colours(Lang::Shell, "for f in $done --if a=then; do :; done"),
        [
            (1, "for", K::Keyword),
            (1, "in", K::Keyword),
            (1, "do", K::Keyword),
            (1, "done", K::Keyword),
        ]
    );
}

#[test]
fn a_heredoc_body_is_a_string_so_an_apostrophe_in_it_opens_nothing() {
    let text = "cat <<'EOF' > out.json\n{\"reason\": \"don't\"}\nEOF\nexit 0\ncat <<-END\n\tbody\n\tEND\ndone";
    assert_eq!(
        colours(Lang::Shell, text),
        [
            (1, "'EOF'", K::String),
            (2, "{\"reason\": \"don't\"}", K::String),
            (3, "EOF", K::String),
            (4, "exit", K::Keyword),
            (4, "0", K::Number),
            (5, "END", K::String),
            (6, "\tbody", K::String),
            (7, "\tEND", K::String),
            (8, "done", K::Keyword),
        ]
    );
}

#[test]
fn a_shift_inside_arithmetic_is_not_a_heredoc() {
    assert_eq!(
        colours(Lang::Shell, "echo $((1 << 2))\nx='y'"),
        [
            (1, "1", K::Number),
            (1, "2", K::Number),
            (2, "'y'", K::String)
        ]
    );
}

#[test]
fn quoted_strings_run_across_lines_until_they_close() {
    assert_eq!(
        colours(Lang::Shell, "echo \"open\nstill\" done"),
        [
            (1, "\"open", K::String),
            (2, "still\"", K::String),
            (2, "done", K::Keyword),
        ]
    );
}

#[test]
fn columns_after_chinese_text_and_emoji_count_utf16_units_not_bytes() {
    let at: Vec<(u32, u32, K)> = tokens(Lang::Shell, "echo 你好😀 'x' # 注释")
        .into_iter()
        .map(|t| (t.start, t.end, t.kind))
        .collect();
    assert_eq!(at, [(10, 13, K::String), (14, 18, K::Comment)]);
}

#[test]
fn half_written_shell_never_breaks_the_lexer() {
    assert_every_prefix_well_formed(
        Lang::Shell,
        "#!/bin/sh\nif [ \"$a\" = 'b' ]; then\n  cat <<-\"END\" | x\n\tdon't 名字\n\tEND\nfi # 😀\necho $((1 << 2)) $'\\n' \\\n done",
    );
}
