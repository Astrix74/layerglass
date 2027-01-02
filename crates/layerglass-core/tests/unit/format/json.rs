use super::parser::MAX_DEPTH;
use super::*;
use serde_json::Value;

fn code(text: &str) -> Code {
    match parse(text) {
        Ok(_) => panic!("{text:?} parsed"),
        Err(e) => e.code,
    }
}

/// Converts a node to the `serde_json` value representation to compare the two readers.
fn to_serde(node: &Node) -> Value {
    match &node.value {
        Json::Null => Value::Null,
        Json::Bool(b) => Value::Bool(*b),
        Json::Number(n) => serde_json::from_str(n).expect("a number serde_json reads"),
        Json::String(s) => Value::String(s.clone()),
        Json::Array(items) => Value::Array(items.iter().map(to_serde).collect()),
        Json::Object(members) => {
            let mut map = serde_json::Map::new();
            for m in members {
                map.insert(m.name.clone(), to_serde(&m.value));
            }
            Value::Object(map)
        }
    }
}

/// Checks each input for agreement between the two readers on whether to accept it and what value
/// it produces.
fn agrees(text: &str) {
    let theirs = serde_json::from_str::<Value>(text);
    match parse(text) {
        Ok(node) => {
            let theirs =
                theirs.unwrap_or_else(|e| panic!("{text:?}: only Layerglass accepts it ({e})"));
            assert_eq!(to_serde(&node), theirs, "{text:?}");
        }
        Err(e) => assert!(
            theirs.is_err(),
            "{text:?}: only serde_json accepts it ({e:?})"
        ),
    }
}

#[test]
fn reads_what_serde_json_reads() {
    for text in [
        "{}",
        "[]",
        " {\"a\" : 1 , \"b\":[true,false,null]}\n",
        r#"{"model":"opus","n":-0.5e+3,"z":0,"e":1E2}"#,
        r#""\u00e9\u4e2d\ud83d\ude00 \" \\ \/ \b \f \n \r \t""#,
        r#"{"a":{"b":{"c":[[[]]]}}}"#,
        r#"{"dup":1,"dup":2}"#,
        "\"中文 key\"",
        "123",
        "-0",
        "{\"a\":1,}",
        "[1,]",
        "[1 2]",
        "{\"a\" 1}",
        "{a:1}",
        "{'a':1}",
        "// note\n{}",
        "{} /* x */",
        "\u{feff}{}",
        "01",
        "1.",
        ".5",
        "+1",
        "-",
        "1e",
        "1e+",
        "NaN",
        "Infinity",
        "tru",
        "nul",
        "\"a\tb\"",
        "\"a\nb\"",
        "\"\\x\"",
        "\"\\u12\"",
        "\"\\u12g4\"",
        "{\"a\":1}}",
        "[",
        "{",
        "{\"a\":",
        "\"open",
        "",
        "   ",
        "[1,2,3,[4,[5]],{\"k\":\"v\"}]",
    ] {
        agrees(text);
    }
}

/// Checks parsing against `serde_json` even after randomly deleting, replacing, or duplicating
/// characters.
#[test]
fn broken_variants_agree_with_serde_json() {
    let samples = [
        r#"{"model": "opus", "permissions": {"allow": ["Bash(git log:*)", "Read"], "deny": []}, "env": {"A": "1"}}"#,
        r#"[{"context": "Chat", "bindings": {"ctrl+e": "chat:externalEditor", "ctrl+s": null}}]"#,
        r#"{"n": -12.5, "t": true, "f": false, "z": null, "s": "a\"b\\c", "u": "\u00e9"}"#,
    ];
    let pieces = [
        ",", "}", "]", "{", "[", ":", "\"", " ", "\n", "/", "0", "a", "\\", "-", ".",
    ];
    let mut seed: u64 = 0x2545_f491_4f6c_dd1d;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    for sample in samples {
        for _ in 0..1500 {
            let chars: Vec<char> = sample.chars().collect();
            let at = next(chars.len());
            let mut text: String = chars[..at].iter().collect();
            match next(3) {
                0 => {}
                1 => text.push_str(pieces[next(pieces.len())]),
                _ => text.push(chars[at]),
            }
            let skip = if next(2) == 0 { at + 1 } else { at };
            text.extend(chars[skip.min(chars.len())..].iter());
            agrees(&text);
        }
    }
}

#[test]
fn names_the_mistake_and_where_it_is() {
    let text = "{\n  \"a\": 1\n  \"b\": 2\n}";
    let e = parse(text).err().expect("broken");
    assert_eq!(e.code, Code::ExpectedCommaOrBrace);
    let index = LineIndex::new(text);
    assert_eq!((index.line(e.at), index.column(e.at)), (3, 3));

    let trailing = "{\n  \"a\": 1,\n}";
    let e = parse(trailing).err().expect("broken");
    assert_eq!(e.code, Code::TrailingComma);
    assert_eq!(
        LineIndex::new(trailing).line(e.at),
        2,
        "points at the comma, not the brace"
    );

    assert_eq!(code("{\"a\": 1 // why\n}"), Code::Comment);
    assert_eq!(code("\u{feff}{}"), Code::ByteOrderMark);
    assert_eq!(code("{\"a\": \"open\n}"), Code::UnclosedString);
    assert_eq!(code("\"a\tb\""), Code::ControlCharacter);
    assert_eq!(code("[01]"), Code::BadNumber);
    assert_eq!(code("{} {}"), Code::ExtraText);
    assert_eq!(code(" "), Code::Empty);
    assert_eq!(code("{\"a\" 1}"), Code::ExpectedColon);
    assert_eq!(code("{1:2}"), Code::ExpectedKey);
    assert_eq!(code("[1 2]"), Code::ExpectedCommaOrBracket);
}

#[test]
fn columns_count_utf16_like_the_viewer() {
    let text = "{\"中😀\": x}";
    let e = parse(text).err().expect("broken");
    // `{"中😀": ` occupies 1 + 1 + 1 + 2 + 1 + 1 + 1 = 8 UTF-16 code units before the x.
    assert_eq!(LineIndex::new(text).column(e.at), 9);
}

#[test]
fn keeps_positions_of_keys_and_values() {
    let text = "{\n  \"model\": \"opus\",\n  \"n\": [1, 2]\n}";
    let node = parse(text).expect("valid");
    let members = node.members().expect("object");
    assert_eq!(&text[members[0].name_at.clone()], "\"model\"");
    assert_eq!(
        &text[members[0].value.start..members[0].value.end],
        "\"opus\""
    );
    assert_eq!(
        &text[members[1].value.start..members[1].value.end],
        "[1, 2]"
    );
    let index = LineIndex::new(text);
    assert_eq!(index.line(members[1].name_at.start), 3);
}

#[test]
fn the_last_of_a_repeated_key_counts() {
    let node = parse(r#"{"a": 1, "b": 2, "a": 3}"#).expect("valid");
    let names: Vec<&str> = last_members(node.members().expect("object"))
        .into_iter()
        .map(|m| m.name.as_str())
        .collect();
    assert_eq!(names, ["b", "a"]);
    assert!(matches!(&node.get("a").expect("a").value, Json::Number(n) if n == "3"));
}

#[test]
fn a_lone_surrogate_becomes_a_replacement_character() {
    let node = parse(r#""\ud800x\udc00""#).expect("JSON.parse accepts lone surrogates");
    assert_eq!(node.as_str(), Some("\u{fffd}x\u{fffd}"));
    let pair_then_lone = parse(r#""\ud83d\ud83d\ude00""#).expect("valid");
    assert_eq!(pair_then_lone.as_str(), Some("\u{fffd}😀"));
}

#[test]
fn deep_nesting_is_refused_without_crashing() {
    let deep = format!(
        "{}{}",
        "[".repeat(MAX_DEPTH + 10),
        "]".repeat(MAX_DEPTH + 10)
    );
    assert_eq!(code(&deep), Code::TooDeep);
    let fine = format!("{}{}", "[".repeat(100), "]".repeat(100));
    agrees(&fine);
}

#[test]
fn jsonc_allows_comments_and_one_trailing_comma_only() {
    use crate::model::Lang::Jsonc;
    let raw = "{/* 注 */ \"key\": [1, // a\n ],}";
    let tree = parse_as(Jsonc, raw).unwrap();
    assert_eq!(&raw[tree.members().unwrap()[0].name_at.clone()], "\"key\"");
    for bad in [
        "[1,,]",
        "[,]",
        "{,}",
        "{a:1}",
        "'x'",
        "+1",
        "NaN",
        "\u{feff}1",
        "1 /*",
    ] {
        assert!(parse_as(Jsonc, bad).is_err(), "{bad}");
    }
    assert_eq!(
        parse_as(Jsonc, "[] /*").err(),
        Some(Error {
            at: 3,
            code: Code::UnclosedComment
        })
    );
}

#[test]
fn json5_names_strings_and_spans() {
    use crate::model::Lang::Json5;
    let raw = "{/* x */ 名字: 'a',\\u540d字:'b\\\r\nc\\\u{2028}d\\\u{2029}e\\\rf',}";
    let tree = parse_as(Json5, raw).unwrap();
    let entries = tree.members().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(&raw[entries[0].name_at.clone()], "名字");
    assert_eq!(&raw[entries[0].value.string_range()], "a");
    assert_eq!(tree.get("名字").unwrap().as_str(), Some("bcdef"));
    for (s, expected) in [
        (r#"'\x41\v\0\a\$\中\'\"'"#, "A\u{b}\0a$中'\""),
        ("'a\t\u{2028}\u{2029}'", "a\t\u{2028}\u{2029}"),
        (r#""\uD83D\uDE00""#, "😀"),
    ] {
        assert_eq!(parse_as(Json5, s).unwrap().as_str(), Some(expected));
    }
}

#[test]
fn json5_grammar() {
    use crate::model::Lang::Json5;
    for good in [
        "{_0:0,$:0,true:true,null:null,Ⅷ:false,π\u{200c}\u{200d}\u{301}‿:[],}",
        "[0xFe,-0X01,+0xff,.5,1.,+.2e+2,-2.E3,Infinity,-Infinity,+NaN,NaN,]",
        "\t\u{b}\u{c} \u{a0}\u{feff}\u{2000}\u{3000}\r\n//x\u{2028}//y\u{2029}0",
        "/*x*/'abc'//y",
        r#"{a\u0030:0}"#,
    ] {
        parse_as(Json5, good).unwrap_or_else(|e| panic!("{good:?} {e:?}"));
    }
    for bad in [
        "",
        "/*/",
        "true false",
        "{,}",
        "[,]",
        "[1,,2]",
        "{a:0,,}",
        "{1:0}",
        "{a-b:0}",
        "{😀:0}",
        "{\u{200d}:0}",
        r"{\u0031:0}",
        r"{a\u0020:0}",
        r"{\x41:0}",
        "undefined",
        "'\n'",
        "'\r'",
        r"'\1'",
        r"'\09'",
        r"'\x1'",
        r"'\u0xx0'",
        "01",
        "-00.2",
        "0b10",
        "0o7",
        "0x",
        "0x-1",
        ".",
        "+.",
        ".e3",
        "1.e",
        "--2",
        "+ 2",
        "nan",
        "INF",
        "1_0",
        "\u{85}1",
    ] {
        assert!(parse_as(Json5, bad).is_err(), "{bad:?}");
    }
    assert!(parse_as(Json5, &"[".repeat(MAX_DEPTH + 2)).is_err());
}
