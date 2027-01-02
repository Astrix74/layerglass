use super::{KEPT, RUN, changed_lines, gist, keep, line, masked, paragraph, start};
use crate::redact::{find, mask};

#[test]
fn a_cut_never_splits_a_character() {
    assert_eq!(start("层镜层镜", 7), ("层镜", true));
    assert_eq!(start("层镜", 6), ("层镜", false));
    assert_eq!(
        &*keep(&format!("  {}", "层".repeat(2_000))),
        "层".repeat(682)
    );
}

#[test]
fn a_cut_drops_the_value_it_splits_but_keeps_the_rest_of_a_minified_file() {
    let secret = format!("TOKEN={} after", "k".repeat(4_000));
    assert_eq!(masked(&format!("one two {secret}"), 100), "one two…");
    let row = r#"{"name":"shop","password":"p@ss,word"},"#;
    let minified = row.repeat(1_000);
    let cut = masked(&minified, row.len() * 10 - 6);
    let kept = r#"{"name":"shop","password":""#;
    assert_eq!(cut, format!("{}{kept}…", mask(&row.repeat(9))));
    let short = row.repeat(20);
    assert_eq!(masked(&short, row.len() * 10 - 6), "…");
    assert_eq!(masked(&"x".repeat(100_000), 100), "…");
}

/// Every way to write a secret that depends on the text around it, with words before and after.
const SECRETS: [&str; 16] = [
    r#"password = "correct horse battery staple" and more"#,
    r#"{"password": "correct horse battery staple", "theme": "dark"}"#,
    r#"password: 'correct horse battery staple' # kept here"#,
    r#"Bash(env API_KEY=\"correct horse\" run) and more"#,
    "Cookie: a=b; c=d\n`Cookie: a=b; c=d` and more",
    "login --token 'correct horse' --verbose",
    "curl -u 'me:correct horse' https://example.com and more",
    "postgres://me:p@ss@example.com/shop and more",
    "Bearer abcdefghijklmnopqrstuvwxyz and more",
    "sk-abcdefghijklmnopqrstuvwxyz and ghp_abcdefghijklmnopqrstuvwxyz",
    "${API_TOKEN:-correct horse} and more",
    "password: |\n  correct horse\n  battery staple\ntheme: dark\n",
    "<key>password</key>\n<string>correct horse</string>\n<key>theme</key>\n<string>dark</string>",
    "{\n  \"password\" => \"correct horse\nbattery\"\n  \"theme\" => \"dark\"\n}",
    "defaults write demo password 'correct horse' && echo done",
    "-----BEGIN PRIVATE KEY-----\nsynthetic\nkey\n-----END PRIVATE KEY-----\nand more",
];

/// Checks that every excerpt is the beginning of the full text with its secrets masked.
fn assert_cuts_hide_as_much(text: &str) {
    let full = mask(text);
    for limit in (0..text.len()).filter(|&at| text.is_char_boundary(at)) {
        let cut = masked(text, limit);
        let shown = cut.strip_suffix('…').unwrap_or(&cut);
        assert!(full.starts_with(shown), "{limit} {cut:?}");
    }
}

#[test]
fn a_cut_never_shows_what_the_full_text_hides() {
    for one in SECRETS {
        assert!(!find(one).is_empty(), "{one}");
        assert_cuts_hide_as_much(one);
    }
    for pair in SECRETS.windows(2) {
        assert_cuts_hide_as_much(&format!("前文 {}\n{}", pair[0], pair[1]));
    }
}

#[test]
fn a_long_value_stays_hidden_however_far_its_quotes_are_from_the_cut() {
    let long = "y ".repeat(3_000);
    let text = format!("pass=\"x {long}\" and more");
    for limit in [8, 100, 5_000] {
        let shown = masked(&text, limit);
        assert!(!shown.contains(['x', 'y']), "{limit} {shown}");
    }
    let text = format!("{} pass=\"x {long}\" and more", ".".repeat(KEPT - 9));
    assert!(!keep(&text).contains('x'));

    // The longest value that doesn't count as data, followed by quotes of different lengths.
    for quote in ["\"", "\\\""] {
        let open = format!("{quote}pass{quote}: {quote}");
        let text = format!("{open}a1 {}{quote} and more", "y".repeat(RUN));
        let shown = masked(&text, open.len() + 3);
        assert!(!shown.contains("a1"), "{shown}");
    }
}

#[test]
fn the_first_paragraph_ends_at_a_blank_line() {
    assert_eq!(
        paragraph("\n Update the checkout page\nInclude shipping costs\n \t\n1. Checklist"),
        "Update the checkout page\nInclude shipping costs\n"
    );
    assert_eq!(paragraph("One sentence"), "One sentence");
    assert_eq!(
        paragraph("## Fix the title\n\nRead the docs first"),
        "Fix the title\n"
    );
    assert_eq!(paragraph("#42 is still open"), "#42 is still open");
    assert_eq!(paragraph(" \n"), "");
}

#[test]
fn the_gist_of_a_reply_skips_headings_and_keeps_what_a_colon_introduces() {
    assert_eq!(gist("Done.\n\n## Changes\n\n- a.txt"), "Done.\n");
    assert_eq!(
        gist("## Results\n\n### Tests\nAll tests passed.\n\nMore"),
        "All tests passed.\n"
    );
    assert_eq!(
        gist("改了两处：\n\n- 一\n- 二\n\n完"),
        "改了两处：\n\n- 一\n- 二\n"
    );
    assert_eq!(gist("改了两处：\n"), "改了两处：\n");
    assert_eq!(gist("# Done\n"), "Done");
    assert_eq!(gist("#12 is fixed"), "#12 is fixed");
    assert_eq!(gist(""), "");
}

#[test]
fn a_heading_after_a_colon_stays_whole() {
    assert_eq!(
        gist("Here is what changed:\n\n## Checkout page\n\n- a.txt"),
        "Here is what changed:\n\nCheckout page\n"
    );
    assert_eq!(
        gist("检查完成，结果如下：\n\n# 配置全景\n\n正文"),
        "检查完成，结果如下：\n\n配置全景\n"
    );
}

#[test]
fn the_gist_has_only_whole_lines_of_the_reply() {
    // Every reply that up to five of these pieces can form.
    let pieces = ["#", "##", " ", "\n", "\n\n", "：", ":", "景", "a"];
    let mut texts = vec![String::new()];
    for _ in 0..5 {
        texts = texts
            .iter()
            .flat_map(|text| pieces.map(|piece| format!("{text}{piece}")))
            .collect();
        for text in &texts {
            let whole = |line: &str| {
                text.lines()
                    .map(str::trim)
                    .any(|own| line == own || line == own.trim_start_matches('#').trim_start())
            };
            let gist = gist(text);
            assert!(
                gist.lines().map(str::trim).all(whole),
                "{gist:?} in {text:?}"
            );
        }
    }
}

#[test]
fn longer_messages_do_not_increase_the_text_kept_per_turn_or_step() {
    use crate::model::{Speaker, StepKind};
    use crate::sessions::{Index, Span, Step};

    for len in [4096, 4 * 1024 * 1024] {
        let text = "x".repeat(len as usize);
        let at = Span::Line { at: 0, len };
        let mut index = Index::default();
        index.turn(Speaker::User, &text, None, at);
        index.step(Step::new(StepKind::Reply, &text, None, at));
        assert!(index.turns[0].shortened);
        assert_eq!(&*index.turns[0].text, "…");
        assert!(index.steps[0].shortened);
        assert_eq!(&*index.steps[0].title, "…");
    }
}

#[test]
fn one_line_joins_blanks_and_marks_what_was_left_out() {
    assert_eq!(line("cargo  test\n  --locked", 40), "cargo test --locked");
    assert_eq!(line("cargo test --locked", 11), "cargo test…");
    assert_eq!(line(&"x".repeat(30), 10), format!("{}…", "x".repeat(10)));
}

#[test]
fn file_names_in_a_diff_are_not_changes() {
    let diff = "--- a/x\n+++ b/x\n@@ -1 +1,2 @@\n-old\n+new\n+more\n same";
    assert_eq!(changed_lines(diff.lines()), (2, 1));
}

#[test]
fn header_like_changes_consume_the_hunk_before_the_next_files_header() {
    let diff = "--- old\n+++ new\n@@ -5,2 +5,2 @@ table\n text\n--- old\n\\ No newline at end of file\n+++ new\n--- next\n+++ next\n@@ -0,0 +1 @@\n+++ added\n--- last\n+++ last";
    assert_eq!(changed_lines(diff.lines()), (2, 1));
}

#[test]
fn cuts_discard_the_whole_ascii_run_and_mask_unterminated_private_keys() {
    assert_eq!(masked("前文 abc=123:", 11), "前文…");
    assert_eq!(masked("abc 下一句", 3), "abc");
    assert_eq!(masked("abc中文", 4), "abc");
    assert_eq!(masked("abc", 3), "abc");
    let text = "前文 -----BEGIN PRIVATE KEY-----\nsynthetic\nmore";
    assert_eq!(
        crate::redact::mask(text),
        "前文 ••••••••\n••••••••\n••••••••"
    );
}
