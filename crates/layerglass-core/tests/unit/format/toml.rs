use super::*;

const TEXT: &str = r#"model = "gpt" # a comment
notify = ["python3", "/a/b.py"]
a.b.c = 1
multi = """
line"""

[mcp_servers.context7]
command = "npx"
env = { TOKEN = "abc" }

[plugins."github@openai-curated"]
enabled = true

[[hooks.Stop]]
matcher = "x"
[[hooks.Stop.hooks]]
type = "command"
"#;

fn at<'a>(text: &'a str, range: &std::ops::Range<usize>) -> &'a str {
    &text[range.clone()]
}

#[test]
fn keys_and_values_keep_where_they_are_written() {
    let node = parse(TEXT).expect("valid");
    let members = node.members().expect("a table");
    let model = &members[0];
    assert_eq!(at(TEXT, &model.name_at), "model");
    assert_eq!(&TEXT[model.value.start..model.value.end], "\"gpt\"");
    assert_eq!(node.get("model").and_then(Node::as_str), Some("gpt"));
    let server = node
        .get("mcp_servers")
        .and_then(|m| m.get("context7"))
        .expect("server");
    assert_eq!(server.get("command").and_then(Node::as_str), Some("npx"));
    let token = server.get("env").and_then(|e| e.get("TOKEN")).expect("env");
    assert_eq!(&TEXT[token.start..token.end], "\"abc\"");
    // Parse quoted keys to their actual names but include the quotes in their source ranges.
    let plugins = node
        .get("plugins")
        .and_then(Node::members)
        .expect("plugins");
    assert_eq!(plugins[0].name, "github@openai-curated");
    assert_eq!(at(TEXT, &plugins[0].name_at), "\"github@openai-curated\"");
    // The table's source range should cover its values.
    let table = node.get("mcp_servers").expect("table");
    assert!(table.end >= token.end);
}

#[test]
fn an_array_of_tables_is_a_list_and_a_long_string_keeps_its_full_span() {
    let node = parse(TEXT).expect("valid");
    let stop = node
        .get("hooks")
        .and_then(|h| h.get("Stop"))
        .expect("event");
    let Json::Array(groups) = &stop.value else {
        panic!("a list");
    };
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].get("matcher").and_then(Node::as_str), Some("x"));
    let multi = node.get("multi").expect("multi");
    assert_eq!(multi.as_str(), Some("line"));
    assert_eq!(&TEXT[multi.string_range()], "\nline");
    assert_eq!(&TEXT[multi.start..multi.end], "\"\"\"\nline\"\"\"");
}

#[test]
fn a_broken_file_says_where() {
    let e = parse("a = 1\n[b\n").err().expect("broken");
    assert_eq!(e.code, ParseErrorCode::TomlSyntax);
    assert!(e.at >= 6, "{}", e.at);
}

#[test]
fn an_empty_file_is_an_empty_table() {
    let node = parse("").expect("valid");
    assert!(node.members().is_some_and(<[Member]>::is_empty));
}

#[test]
fn dotted_tables_start_at_their_first_written_member() {
    let text = "title = 'test'\n\nprofiles.work.model = 'gpt'\nprofiles.work.retry = 2\n";
    let root = parse(text).unwrap();
    let profiles = root.get("profiles").unwrap();
    let work = profiles.get("work").unwrap();
    assert_eq!(
        &text[profiles.start..profiles.end],
        "profiles.work.model = 'gpt'\nprofiles.work.retry = 2"
    );
    assert!(work.start >= text.find("profiles.work").unwrap());
    assert_eq!(
        crate::format::json::LineIndex::new(text).line(work.start),
        3
    );
}

#[test]
fn unquoted_dates_keep_all_their_characters_in_the_content_span() {
    let text = "date = 2026-11-13\n";
    let root = parse(text).unwrap();
    let date = root.get("date").unwrap();
    assert_eq!(&text[date.string_range()], "2026-11-13");
}
