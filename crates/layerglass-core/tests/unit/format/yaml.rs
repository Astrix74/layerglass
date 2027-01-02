use super::*;

#[test]
fn nested_maps_lists_and_scalar_types_keep_source_bytes() {
    let text = "名称: 中文\nhooks:\n  Stop:\n    - matcher: 'it''s done'\n      hooks: [{type: command, command: echo ready}]\ncount: 12\nenabled: true\nempty: null\n";
    let root = parse(text, 4).expect("yaml");
    let name = root.get("名称").expect("name");
    assert_eq!(name.as_str(), Some("中文"));
    assert_eq!(&text[name.start - 4..name.end - 4], "中文");
    let Json::Array(groups) = &root.get("hooks").unwrap().get("Stop").unwrap().value else {
        panic!("array")
    };
    assert_eq!(
        groups[0].get("matcher").and_then(Node::as_str),
        Some("it's done")
    );
    assert!(matches!(root.get("count").unwrap().value, Json::Number(_)));
    assert!(matches!(
        root.get("enabled").unwrap().value,
        Json::Bool(true)
    ));
    assert!(matches!(root.get("empty").unwrap().value, Json::Null));
}

#[test]
fn quoted_plain_and_block_strings_have_correct_content_ranges() {
    let text = "quoted: \"中文\\nnext\" # comment\nplain: hello\n  world # comment\nliteral: |-\n  first\n  # still text\n# outside\nfolded: >\n  one\n  two\n";
    let root = parse(text, 0).expect("yaml");
    let quoted = root.get("quoted").unwrap();
    assert_eq!(quoted.as_str(), Some("中文\nnext"));
    assert_eq!(&text[quoted.string_range()], "中文\\nnext");
    let plain = root.get("plain").unwrap();
    assert_eq!(plain.as_str(), Some("hello world"));
    assert_eq!(&text[plain.string_range()], "hello\n  world");
    let literal = root.get("literal").unwrap();
    assert_eq!(literal.as_str(), Some("first\n# still text"));
    assert_eq!(&text[literal.string_range()], "first\n  # still text");
    assert_eq!(root.get("folded").unwrap().as_str(), Some("one two\n"));
}

#[test]
fn anchors_preserve_the_definition_location_and_cycles_fail() {
    let text = "base: &base {token: secret-value, names: [one, two]}\ncopy: *base\n";
    let root = parse(text, 0).expect("yaml");
    let original = root.get("base").unwrap().get("token").unwrap();
    let alias = root.get("copy").unwrap().get("token").unwrap();
    assert_eq!(alias.as_str(), original.as_str());
    assert_eq!(alias.string_range(), original.string_range());
    assert_eq!(
        parse("loop: &loop [*loop]\n", 0).err().unwrap().code,
        ParseErrorCode::YamlAliasLimit
    );
    let mut bomb = "a: &a [long-string, long-string]\n".to_owned();
    for i in 0..20 {
        let previous = if i == 0 {
            "a".to_owned()
        } else {
            format!("v{}", i - 1)
        };
        bomb.push_str(&format!(
            "v{i}: &v{i} [*{previous}, *{previous}, *{previous}]\n"
        ));
    }
    assert!(parse(&bomb, 0).is_err());
}

#[test]
fn invalid_yaml_returns_byte_position_without_source_text() {
    let error = parse("名称: \"unterminated\n", 4).err().expect("invalid");
    assert_eq!(error.code, ParseErrorCode::YamlSyntax);
    assert!(error.at >= 4);
}

#[test]
fn scalar_tags_and_empty_values_use_yaml_types() {
    let root = parse(
        "text: !!str true\nnumber: !!int 12\nmissing:\nempty: |\nnext: done\n",
        0,
    )
    .unwrap();
    assert_eq!(root.get("text").unwrap().as_str(), Some("true"));
    assert!(matches!(root.get("number").unwrap().value, Json::Number(_)));
    assert!(matches!(root.get("missing").unwrap().value, Json::Null));
    assert_eq!(root.get("empty").unwrap().as_str(), Some(""));
    assert_eq!(root.get("next").unwrap().as_str(), Some("done"));
}

#[test]
fn unicode_before_and_inside_blocks_keeps_later_fields_at_their_written_bytes() {
    let text = "名称: 中文😀\nblock: |-\n  中文😀内容\n  下一行\nafter: héllo😀\n";
    let root = parse(text, 0).unwrap();
    let block = root.get("block").unwrap();
    assert_eq!(&text[block.string_range()], "中文😀内容\n  下一行");
    let after = root.get("after").unwrap();
    assert_eq!(&text[after.start..after.end], "héllo😀");
    assert_eq!(after.as_str(), Some("héllo😀"));
}

#[test]
fn block_content_may_start_with_a_pipe_and_keeps_trailing_spaces() {
    let text = "value: |-\n  |part  \n";
    let root = parse(text, 0).unwrap();
    let value = root.get("value").unwrap();
    assert_eq!(value.as_str(), Some("|part  "));
    assert_eq!(&text[value.string_range()], "|part  ");
}

#[test]
fn yaml_report_values_use_the_file_secret_ranges_for_each_scalar_style() {
    use crate::model::Lang;
    use crate::sources::Masker;
    let text = "---\nmetadata:\n  token: x\n  password: 'CANARY-quoted'\n  client-key-data: |-\n    CANARY-first\n    CANARY-second\n  note: \"https://user:\\x43ANARY-escaped@example.com\"\n---\nBody";
    let (parsed, secrets) = crate::sources::parse(Lang::Markdown, text);
    let root = parsed.unwrap().unwrap();
    let metadata = root.get("metadata").unwrap();
    let mask = Masker::new(text, &secrets);
    let token = metadata.get("token").unwrap();
    let (shown, index) = mask.string(token, token.as_str().unwrap());
    assert_eq!(shown, crate::redact::MASK);
    assert_eq!(&text[secrets[index.unwrap() as usize].clone()], "x");
    let block = metadata.get("client-key-data").unwrap();
    let (shown, index) = mask.string(block, block.as_str().unwrap());
    assert!(!shown.contains("CANARY"));
    assert!(index.is_none(), "a multi-line value has per-line reveals");
    let escaped = metadata.get("note").unwrap();
    let (shown, index) = mask.string(escaped, escaped.as_str().unwrap());
    assert_eq!(shown, crate::redact::MASK);
    assert!(text[secrets[index.unwrap() as usize].clone()].contains("x43ANARY"));
    assert!(!mask.masked(0..text.len()).contains("CANARY"));
}

#[test]
fn alias_depth_and_exponential_expansion_are_bounded() {
    let mut text = "base: &base [end]\n".to_owned();
    for i in 0..300 {
        let previous = if i == 0 {
            "base".to_owned()
        } else {
            format!("v{}", i - 1)
        };
        text.push_str(&format!("v{i}: &v{i} [*{previous}]\n"));
    }
    assert!(parse(&text, 0).is_err());
}

#[test]
fn containers_of_aliases_cover_the_references_while_values_point_to_the_definition() {
    let text = "base: &base known\nlist:\n  - *base\nmap:\n  item: *base\nafter: done\n";
    let root = parse(text, 0).unwrap();
    let list = root.get("list").unwrap();
    assert_eq!(&text[list.start..list.end], "- *base");
    let map = root.get("map").unwrap();
    assert_eq!(&text[map.start..map.end], "item: *base");
    let alias = map.get("item").unwrap();
    assert_eq!(&text[alias.start..alias.end], "known");
    assert_eq!(root.get("after").unwrap().as_str(), Some("done"));
}

#[test]
fn block_sequence_spans_stop_before_the_next_dash_and_empty_entries_cover_their_dash() {
    for ending in ["\n", ""] {
        let text = format!("items:\n  - first\n  -\n  - # empty{ending}");
        let root = parse(&text, 0).unwrap();
        let Json::Array(items) = &root.get("items").unwrap().value else {
            panic!("array")
        };
        assert_eq!(&text[items[0].start..items[0].end], "first");
        for item in &items[1..] {
            assert!(matches!(item.value, Json::Null));
            assert_eq!(&text[item.start..item.end], "-");
        }
        assert!(items[1].start < items[2].start);
    }
}

#[test]
fn implicit_flow_values_point_to_the_key_and_explicit_empty_values_point_to_the_colon() {
    let text = "metadata: {\n  before\n  , explicit:\n  , final\n}";
    let root = parse(text, 0).unwrap();
    let metadata = root.get("metadata").unwrap();
    for (name, source) in [("before", "before"), ("explicit", ":"), ("final", "final")] {
        let value = metadata.get(name).unwrap();
        assert!(matches!(value.value, Json::Null));
        assert_eq!(&text[value.start..value.end], source);
    }
}

#[test]
fn alias_keys_keep_the_current_reference_and_their_empty_values_keep_the_current_colon() {
    let text = "base: &key 'before'\nprevious: value\nmetadata: {\n  *key :\n  , after: value\n}";
    let root = parse(text, 0).unwrap();
    let metadata = root.get("metadata").unwrap();
    assert_eq!(
        &text[metadata.start..metadata.end],
        "{\n  *key :\n  , after: value\n}"
    );
    let member = metadata
        .members()
        .unwrap()
        .iter()
        .find(|member| member.name == "before")
        .unwrap();
    assert_eq!(&text[member.name_at.clone()], "*key");
    let value = &member.value;
    assert_eq!(value.start, text.find("*key :").unwrap() + "*key ".len());
    assert_eq!(&text[value.start..value.end], ":");
}

#[test]
fn empty_anchors_and_trailing_empty_nested_entries_keep_their_declarations() {
    let text = "base:\n  &empty\ncopy: *empty\nitems:\n  -\n    -\n  -\n";
    let root = parse(text, 4).unwrap();
    let base = root.get("base").unwrap();
    let copy = root.get("copy").unwrap();
    assert_eq!(&text[base.start - 4..base.end - 4], ":");
    assert_eq!((copy.start, copy.end), (base.start, base.end));
    let Json::Array(items) = &root.get("items").unwrap().value else {
        panic!("array")
    };
    let Json::Array(nested) = &items[0].value else {
        panic!("nested array")
    };
    assert_eq!(&text[nested[0].start - 4..nested[0].end - 4], "-");
    assert_eq!(&text[items[1].start - 4..items[1].end - 4], "-");
    assert_eq!(items[1].start - 4, text.rfind('-').unwrap());
}
