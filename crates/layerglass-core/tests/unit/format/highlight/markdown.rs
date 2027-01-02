use crate::format::highlight::tests::{assert_every_prefix_well_formed, colours};
use crate::format::highlight::tokens;
use crate::model::Lang;
use crate::model::TokenKind as K;

#[test]
fn headings_bold_italics_and_rules_get_their_colour() {
    let text = "# Title **x**\nSome **bold** and *em* and __b__ and _e_.\n\n---\n* * *\n- item";
    assert_eq!(
        colours(Lang::Markdown, text),
        [
            (1, "# Title **x**", K::Heading),
            (2, "**bold**", K::Strong),
            (2, "*em*", K::Emphasis),
            (2, "__b__", K::Strong),
            (2, "_e_", K::Emphasis),
            (4, "---", K::Comment),
            (5, "* * *", K::Comment),
        ]
    );
}

#[test]
fn underscores_inside_words_and_stars_between_spaces_are_not_emphasis() {
    assert!(
        colours(
            Lang::Markdown,
            "use snake_case_name and 2 * 3 * 4 or #notaheading"
        )
        .is_empty()
    );
}

#[test]
fn only_the_link_target_is_coloured_and_bare_urls_drop_trailing_punctuation() {
    let text = "See [the guide](docs/guide.md \"Title\") and ![img](a.png).\nVisit https://example.com/a_(b), or <https://x.dev>.\n见 https://例子.cn/页。";
    assert_eq!(
        colours(Lang::Markdown, text),
        [
            (1, "docs/guide.md", K::Link),
            (1, "a.png", K::Link),
            (2, "https://example.com/a_(b)", K::Link),
            (2, "https://x.dev", K::Link),
            (3, "https://例子.cn/页", K::Link),
        ]
    );
}

#[test]
fn inline_code_and_fenced_code_blocks_stay_uncoloured() {
    let text = "Run `**not bold** [x](y)` now\n```sh\n# not a heading **x**\n```\n**after**";
    assert_eq!(colours(Lang::Markdown, text), [(5, "**after**", K::Strong)]);
}

#[test]
fn front_matter_is_read_as_yaml_between_two_comment_fences() {
    let text = "---\nname: x\ntools: [Read]\n---\n# Body";
    assert_eq!(
        colours(Lang::Markdown, text),
        [
            (1, "---", K::Comment),
            (2, "name", K::Key),
            (2, "x", K::String),
            (3, "tools", K::Key),
            (3, "Read", K::String),
            (4, "---", K::Comment),
            (5, "# Body", K::Heading),
        ]
    );
    // Without a closing fence, there's no front matter. Treat the first line as a Markdown thematic
    // break.
    assert_eq!(
        colours(Lang::Markdown, "---\nname: x"),
        [(1, "---", K::Comment)]
    );
}

#[test]
fn html_comments_are_comments_even_across_lines() {
    let text = "a <!-- one --> b\n<!-- two\n**not bold**\n--> **bold**";
    assert_eq!(
        colours(Lang::Markdown, text),
        [
            (1, "<!-- one -->", K::Comment),
            (2, "<!-- two", K::Comment),
            (3, "**not bold**", K::Comment),
            (4, "-->", K::Comment),
            (4, "**bold**", K::Strong),
        ]
    );
}

#[test]
fn a_link_inside_bold_keeps_its_colour_and_the_bold_fills_around_it() {
    assert_eq!(
        colours(Lang::Markdown, "**see [a](b) now**"),
        [
            (1, "**see [a](", K::Strong),
            (1, "b", K::Link),
            (1, ") now**", K::Strong),
        ]
    );
}

#[test]
fn columns_after_chinese_text_and_emoji_count_utf16_units_not_bytes() {
    let at: Vec<(u32, u32, K)> = tokens(Lang::Markdown, "中文😀 **粗体** [链接](地址)")
        .into_iter()
        .map(|t| (t.start, t.end, t.kind))
        .collect();
    assert_eq!(at, [(5, 11, K::Strong), (17, 19, K::Link)]);
}

#[test]
fn half_written_markdown_never_breaks_the_lexer() {
    assert_every_prefix_well_formed(
        Lang::Markdown,
        "---\nname: \"x\n  y\"\n---\n# 标题 😀\n**粗 *a* [l](u)** _b_ `c` <https://x> https://y.z/(a)).\n<!-- c\n--> ```\n```js\n*x*\n```\n***",
    );
}
