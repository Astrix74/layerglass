//! Reads an entire temporary configuration file to verify that syntax highlighting uses positions
//! in the masked text and the view never shows the original values.
// Writes fixtures only in temporary directories.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use crate::fixtures::Fixture;
use layerglass_core::model::TokenKind;
use layerglass_core::scan;

const SETTINGS: &str = r#"{
  "model": "opus",
  "env": {
    "GITHUB_TOKEN": "ghp_CANARYabcdefghijklmnopqrstuvwxyz0123",
    "名字😀": 3
  },
  "autoConnectIde": true
}
"#;

#[test]
fn colours_line_up_with_the_masked_text_and_never_carry_the_secret() {
    let fx = Fixture::new();
    fx.home(".claude/settings.json", SETTINGS);
    let s = scan(&fx.roots);
    let file = s
        .report()
        .files
        .iter()
        .find(|f| f.path == "~/.claude/settings.json")
        .expect("the settings file");
    let view = s.read_file(&file.id).expect("view");
    let lines: Vec<&str> = view.text.split('\n').collect();
    // Use UTF-16 columns to extract each highlighted span from the masked text and check its
    // position and content.
    let coloured: Vec<(u32, String, TokenKind)> = view
        .tokens
        .iter()
        .map(|t| {
            let units: Vec<u16> = lines[t.line as usize - 1].encode_utf16().collect();
            let text = String::from_utf16(&units[t.start as usize..t.end as usize])
                .expect("a token covers whole characters");
            (t.line, text, t.kind)
        })
        .collect();
    let expected = [
        (2, "\"model\"", TokenKind::Key),
        (2, "\"opus\"", TokenKind::String),
        (3, "\"env\"", TokenKind::Key),
        (4, "\"GITHUB_TOKEN\"", TokenKind::Key),
        (4, "\"••••••••\"", TokenKind::String),
        (5, "\"名字😀\"", TokenKind::Key),
        (5, "3", TokenKind::Number),
        (7, "\"autoConnectIde\"", TokenKind::Key),
        (7, "true", TokenKind::Keyword),
    ]
    .map(|(line, text, kind)| (line, text.to_owned(), kind));
    assert_eq!(coloured, expected);
    let json = serde_json::to_string(&view).expect("json");
    assert!(!json.contains("CANARY"), "the secret leaked: {json}");
    assert!(
        json.contains(r#""tokens":[{"line":2,"start":2,"end":9,"kind":"key"}"#),
        "tokens serialize with camelCase kinds: {json}"
    );
}
