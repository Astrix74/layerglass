use super::*;
use crate::format::json::{Json, Node};

fn header(text: &str) -> Node {
    parse(text).expect("front matter").expect("valid YAML")
}

fn strings(node: &Node, key: &str) -> Vec<String> {
    match &node.get(key).expect("field").value {
        Json::String(text) => split_list(text),
        Json::Array(items) => items
            .iter()
            .filter_map(|item| item.as_str().map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    }
}

fn imports_of(text: &str) -> Vec<String> {
    refs(text)
        .into_iter()
        .filter(|r| r.kind == RefKind::Import)
        .map(|r| r.target)
        .collect()
}

#[test]
fn finds_imports_outside_code() {
    let text = "# Notes\nSee @README and @docs/a.md.\n`@skipped` ``@also``\n```\n@in-fence\n```\nmail me@example.com\n@\"quoted\"\n@My\\ Docs/x.md end";
    assert_eq!(imports_of(text), ["README", "docs/a.md", "My Docs/x.md"]);
}

#[test]
fn import_offsets_cover_the_path_only() {
    let text = "中文 @~/notes/a.md。";
    let r = &refs(text)[0];
    assert_eq!(&text[r.start..r.end], "@~/notes/a.md");
}

#[test]
fn finds_local_links_but_not_images_or_web_links() {
    let text = "[guide](~/notes/guide.md) ![img](a.png) [web](https://x.dev) [part](#top) [sp](My%20Notes.md#h)";
    let links: Vec<_> = refs(text)
        .into_iter()
        .filter(|r| r.kind == RefKind::Link)
        .map(|r| r.target)
        .collect();
    assert_eq!(links, ["~/notes/guide.md", "My Notes.md"]);
}

#[test]
fn reads_front_matter_lists_and_skips_it_for_headings() {
    let text = "---\npaths:\n  - \"src/**/*.rs\"\n  - docs/**\nname: x\n---\n\n# Rust rules\n";
    let fm = header(text);
    assert_eq!(strings(&fm, "paths"), ["src/**/*.rs", "docs/**"]);
    assert_eq!(strings(&fm, "name"), ["x"]);
    assert_eq!(first_heading(text).as_deref(), Some("Rust rules"));
    let flow = header("---\npaths: [\"a/**\", b]\n---\n");
    assert_eq!(strings(&flow, "paths"), ["a/**", "b"]);
}

#[test]
fn paths_split_on_commas_outside_braces_and_quotes() {
    let flow = header("---\npaths: [\"src/**/*.{ts,tsx}\", \"lib/**/*.ts\"]\n---\n");
    assert_eq!(
        strings(&flow, "paths"),
        ["src/**/*.{ts,tsx}", "lib/**/*.ts"]
    );
    let plain = header("---\npaths: a/**, b/**\n---\n");
    assert_eq!(strings(&plain, "paths"), ["a/**", "b/**"]);
    let commented = header("---\npaths:\n  - \"x/**\" # the x folder\n---\n");
    assert_eq!(strings(&commented, "paths"), ["x/**"]);
}

#[test]
fn imports_inside_html_comment_blocks_are_skipped() {
    let text = "<!-- notes\n@hidden.md\n-->\n<!-- one line @also-hidden.md -->\n@shown.md\n";
    assert_eq!(imports_of(text), ["shown.md"]);
}

#[test]
fn folded_values_join_their_lines() {
    let fm = header("---\ndescription: >\n  first\n  second\n---\n");
    assert_eq!(strings(&fm, "description"), ["first second"]);
}

#[test]
fn nested_fields_preserve_their_complete_structure() {
    let text = "---\nname: x\nmetadata:\n  version: 4.2.1\nhooks:\n  PreToolUse:\n    - matcher: \"Bash\"\n      hooks:\n        - type: command\nallowed-tools:\n  - Read\n  - Bash(x:*)\nempty:\n---\nBody\n";
    let fm = header(text);
    assert_eq!(
        fm.get("metadata").unwrap().get("version").unwrap().as_str(),
        Some("4.2.1")
    );
    let hooks = fm.get("hooks").unwrap().get("PreToolUse").unwrap();
    let Json::Array(items) = &hooks.value else {
        panic!("hooks list")
    };
    assert_eq!(items[0].get("matcher").unwrap().as_str(), Some("Bash"));
    assert_eq!(strings(&fm, "allowed-tools"), ["Read", "Bash(x:*)"]);
    assert_eq!(fm.get("name").unwrap().as_str(), Some("x"));
    assert!(matches!(fm.get("empty").unwrap().value, Json::Null));
    assert_eq!(first_line(text), Some("Body"));
}

#[test]
fn brackets_inside_a_list_dont_end_it() {
    let fm = header(
        "---\npaths: [\"app/[locale]/**\", \"a[1]/**\"]\nglob: [\"app/[x]/**\"]\nhint: \"[a] [b]\"\n---\n",
    );
    assert_eq!(strings(&fm, "paths"), ["app/[locale]/**", "a[1]/**"]);
    assert_eq!(strings(&fm, "glob"), ["app/[x]/**"]);
    assert_eq!(fm.get("hint").unwrap().as_str(), Some("[a] [b]"));
}

#[test]
fn a_plain_value_can_go_on_over_more_lines() {
    let fm = header("---\ndescription: first\n  second\n---\n");
    assert_eq!(
        fm.get("description").unwrap().as_str(),
        Some("first second")
    );
}

#[test]
fn first_heading_ignores_code_fences() {
    assert_eq!(
        first_heading("```\n# not this\n```\n## This one ##\n").as_deref(),
        Some("This one")
    );
    assert_eq!(first_heading("no heading"), None);
}

#[test]
fn mentions_are_not_paths() {
    assert!(looks_like_path("docs/a.md"));
    assert!(looks_like_path("README.md"));
    assert!(looks_like_path("~/x"));
    assert!(!looks_like_path("team"));
}

#[test]
fn inline_code_ends_at_the_next_run_of_backticks_of_the_same_length() {
    // Treat unmatched backtick runs as plain text. Inside code, preserve runs of a different length
    // as content.
    let line = "x `a` y ``b`c`` z ``` w ` q ` e";
    let spans: Vec<&str> = code_spans(line).iter().map(|r| &line[r.clone()]).collect();
    assert_eq!(spans, ["`a`", "``b`c``", "` q `"]);
}

#[test]
fn a_fence_is_a_fence_however_far_it_is_indented() {
    // A code fence in a list item aligns with the item's content. Its contents still count as code.
    let text = "1. Run this:\n\n    ```sh\n    cat @in-list.md\n    ```\n\t~~~\n\t@in-tabs.md\n\t~~~\n@shown.md\n";
    assert_eq!(imports_of(text), ["shown.md"]);
    assert_eq!(
        first_heading("- step\n      ```\n      # not this\n      ```\n# This one\n").as_deref(),
        Some("This one")
    );
}

#[test]
fn a_fence_written_deeper_inside_a_code_block_does_not_close_it() {
    // Use a code block that demonstrates a code fence. Indent the inner fence four spaces more than
    // the outer one.
    let text = "```md\n    ```\n    @in-code.md\n```\n@real.md\n";
    assert_eq!(imports_of(text), ["real.md"]);
    // With an unindented opening fence, CommonMark allows up to three spaces before the closing
    // fence.
    let text = "```\n@in-code.md\n   ```\n@real.md\n";
    assert_eq!(imports_of(text), ["real.md"]);
    // Use the same list indentation for the opening and closing fences of a list item.
    let text = "- step\n    ```\n    @in-code.md\n    ```\n@real.md\n";
    assert_eq!(imports_of(text), ["real.md"]);
}

#[test]
fn a_hash_line_inside_a_block_value_is_part_of_it() {
    let fm = header("---\ndescription: |\n  # Usage\n  run it\n# a comment\nname: x\n---\n");
    assert_eq!(
        fm.get("description").unwrap().as_str(),
        Some("# Usage\nrun it\n")
    );
    assert_eq!(fm.get("name").unwrap().as_str(), Some("x"));
    // Under a key that doesn't declare a block value, an indented line starting with # is still a
    // comment.
    let fm = header("---\ntools:\n  # none yet\n  - Read\n---\n");
    assert_eq!(strings(&fm, "tools"), ["Read"]);
}

#[test]
fn invalid_header_still_leaves_body_and_heading_at_the_right_line() {
    let text = "---\nwrong: [broken\n---\n# Body\n";
    assert!(parse(text).expect("header").is_err());
    assert_eq!(first_line(text), Some("# Body"));
    assert_eq!(first_heading(text).as_deref(), Some("Body"));
}
