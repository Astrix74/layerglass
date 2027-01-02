use super::*;

const TEXT: &str = r#"
# Prompt before viewing PRs
prefix_rule(
    pattern = ["gh", ["pr", "issue"], "view"],
    decision = "prompt",
    justification = "Viewing needs a look, (really)",
    match = ["gh pr view 7888"],
)
prefix_rule(pattern = ["cargo", "test"])
prefix_rule(pattern = ["rm", "-rf"], decision = "forbidden") # no
# prefix_rule(pattern = ["commented", "out"])
"#;

#[test]
fn rules_sit_under_what_they_decide() {
    let r = read(TEXT);
    assert_eq!(r.prompt.len(), 1);
    assert_eq!(r.prompt[0].pattern, "gh pr|issue view");
    assert_eq!(
        r.prompt[0].justification.as_deref(),
        Some("Viewing needs a look, (really)")
    );
    assert_eq!(r.allow[0].pattern, "cargo test");
    assert_eq!(r.forbidden[0].pattern, "rm -rf");
    assert_eq!(r.allow.len() + r.prompt.len() + r.forbidden.len(), 3);
}

#[test]
fn alternatives_can_start_or_end_a_pattern() {
    let r = read(
        "prefix_rule(pattern = [\"git\", [\"push\", \"pull\"]])\nprefix_rule(pattern = [[\"npm\", \"pnpm\"], \"test\"])",
    );
    assert_eq!(r.allow[0].pattern, "git push|pull");
    assert_eq!(r.allow[1].pattern, "npm|pnpm test");
}

#[test]
fn an_escaped_quote_stays_inside_its_string() {
    let r = read(concat!(
        r#"prefix_rule(pattern = ["bash", "-lc", "echo \"hi"], justification = "say \"no\" first")"#,
        "\n",
        r#"prefix_rule(pattern = ["rm"], decision = "forbidden")"#,
    ));
    assert_eq!(r.allow[0].pattern, "bash -lc echo \"hi");
    assert_eq!(
        r.allow[0].justification.as_deref(),
        Some("say \"no\" first")
    );
    assert_eq!(r.forbidden[0].pattern, "rm");
}

#[test]
fn a_rule_with_no_pattern_is_not_a_rule() {
    assert!(read("prefix_rule(decision = \"allow\")").allow.is_empty());
    assert!(read("nothing here").allow.is_empty());
}

#[test]
fn a_long_rules_file_is_read_once_through() {
    // Test the parser with twenty thousand rules to catch repeated scans of the remaining text for
    // each rule.
    let count = 20_000;
    let text: String = (0..count)
        .map(|n| format!("prefix_rule(pattern = [\"tool{n}\", \"run\"])\n"))
        .collect();
    let started = std::time::Instant::now();
    let r = read(&text);
    assert_eq!(r.allow.len(), count);
    assert_eq!(r.allow[count - 1].pattern, format!("tool{} run", count - 1));
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "took {:?}",
        started.elapsed()
    );
}
