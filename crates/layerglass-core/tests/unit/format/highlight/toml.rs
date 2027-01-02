use crate::format::highlight::tests::{assert_every_prefix_well_formed, colours};
use crate::format::highlight::tokens;
use crate::model::Lang;
use crate::model::TokenKind as K;

#[test]
fn keys_headers_and_each_kind_of_value_get_their_colour() {
    let text = r#"model = "gpt-5" # the model
a.b . "c d" = 'raw \n'
[mcp_servers.context7]
enabled = true
timeout = 1_000
ratio = -0.5e+3
[[hooks."Stop"]]
when = 1979-05-27 07:32:00
at = 07:32:00Z
limit = +inf"#;
    assert_eq!(
        colours(Lang::Toml, text),
        [
            (1, "model", K::Key),
            (1, "\"gpt-5\"", K::String),
            (1, "# the model", K::Comment),
            (2, "a.b . \"c d\"", K::Key),
            (2, "'raw \\n'", K::String),
            (3, "[mcp_servers.context7]", K::Key),
            (4, "enabled", K::Key),
            (4, "true", K::Keyword),
            (5, "timeout", K::Key),
            (5, "1_000", K::Number),
            (6, "ratio", K::Key),
            (6, "-0.5e+3", K::Number),
            (7, "[[hooks.\"Stop\"]]", K::Key),
            (8, "when", K::Key),
            (8, "1979-05-27 07:32:00", K::Number),
            (9, "at", K::Key),
            (9, "07:32:00Z", K::Number),
            (10, "limit", K::Key),
            (10, "+inf", K::Number),
        ]
    );
}

#[test]
fn a_multi_line_string_is_coloured_on_every_line_it_touches() {
    let text = "a = \"\"\"\nsay \"hi\"\n# not a comment\n\"\"\"\nb = '''x\n'''\nc = \"\"\"\"quoted\"\"\"\"";
    assert_eq!(
        colours(Lang::Toml, text),
        [
            (1, "a", K::Key),
            (1, "\"\"\"", K::String),
            (2, "say \"hi\"", K::String),
            (3, "# not a comment", K::String),
            (4, "\"\"\"", K::String),
            (5, "b", K::Key),
            (5, "'''x", K::String),
            (6, "'''", K::String),
            (7, "c", K::Key),
            (7, "\"\"\"\"quoted\"\"\"\"", K::String),
        ]
    );
}

#[test]
fn keys_inside_inline_tables_are_keys_and_lines_inside_arrays_are_values() {
    let text = "env = { TOKEN = \"x\", \"a b\" = 2 }\nargs = [\n  \"--port\", 8080, # flag\n  [1, 2],\n]\nnext = false";
    assert_eq!(
        colours(Lang::Toml, text),
        [
            (1, "env", K::Key),
            (1, "TOKEN", K::Key),
            (1, "\"x\"", K::String),
            (1, "\"a b\"", K::Key),
            (1, "2", K::Number),
            (2, "args", K::Key),
            (3, "\"--port\"", K::String),
            (3, "8080", K::Number),
            (3, "# flag", K::Comment),
            (4, "1", K::Number),
            (4, "2", K::Number),
            (6, "next", K::Key),
            (6, "false", K::Keyword),
        ]
    );
}

#[test]
fn an_unclosed_array_ends_at_the_next_line_that_starts_a_key() {
    let text = "args = [\"a\",\nname = \"x\"\n[table]";
    assert_eq!(
        colours(Lang::Toml, text),
        [
            (1, "args", K::Key),
            (1, "\"a\"", K::String),
            (2, "name", K::Key),
            (2, "\"x\"", K::String),
            (3, "[table]", K::Key),
        ]
    );
}

#[test]
fn a_hash_inside_a_string_is_not_a_comment_and_an_unclosed_string_ends_at_the_line() {
    let text = "a = \"#nope\" # yes\nb = \"open\nc = 1";
    assert_eq!(
        colours(Lang::Toml, text),
        [
            (1, "a", K::Key),
            (1, "\"#nope\"", K::String),
            (1, "# yes", K::Comment),
            (2, "b", K::Key),
            (2, "\"open", K::String),
            (3, "c", K::Key),
            (3, "1", K::Number),
        ]
    );
}

#[test]
fn columns_after_chinese_text_and_emoji_count_utf16_units_not_bytes() {
    let at: Vec<(u32, u32, K)> = tokens(Lang::Toml, "\"名\" = \"值😀\" # 注释")
        .into_iter()
        .map(|t| (t.start, t.end, t.kind))
        .collect();
    assert_eq!(
        at,
        [(0, 3, K::Key), (6, 11, K::String), (12, 16, K::Comment)]
    );
}

#[test]
fn half_written_toml_never_breaks_the_lexer() {
    assert_every_prefix_well_formed(
        Lang::Toml,
        "[a.\"b\"]\nk = \"\"\"x\n\"\" \"\"\"\n[[t]]\nv = [1, { x = 'y' }, 1979-05-27 07:32:00] # 注释😀\nz = '''é'''",
    );
}
