use super::*;

fn changed(from: &str, to: &str) -> String {
    let table = include_str!("../../../catalog/claude-code/kinds.json");
    assert!(table.contains(from), "{from} is in the table");
    table.replacen(from, to, 1)
}

#[test]
fn the_kind_tables_follow_the_order_of_the_registered_places() {
    for tool in crate::model::ToolId::supported() {
        let info = tool.descriptor().unwrap();
        let places: Vec<_> = info.places.iter().map(|p| p.kind).collect();
        let (names, unplaced): (Vec<_>, Vec<_>) = tool
            .kind_infos()
            .iter()
            .map(|row| row.kind)
            .partition(|kind| places.contains(kind));
        assert_eq!(names, places, "{}", info.name);
        let plugins_only: &[_] = if matches!(info.key, "claudeCode" | "openClaw") {
            &[crate::model::KindId::CodeIntelligence]
        } else {
            &[]
        };
        assert_eq!(unplaced, plugins_only, "{}", info.name);
    }
}

#[test]
fn translated_sections_and_language_prefixes_are_independent() {
    let json = r##"{
        "checked":"2026-12-26", "lang":{"en":"","zh":"cn/"},
        "kinds":[{"kind":"mcp","name":{"en":"MCP","zh":"MCP"},
        "docs":"https://example.org/{lang}mcp",
        "facts":[{"en":"One.","zh":"一。","link":"https://example.org/{lang}mcp#one",
        "zhAnchor":"一","source":{"words":1,"digest":"abc"}}]}]
    }"##;
    let table = KindTable::read(json).unwrap();
    assert_eq!(
        table.rows[0].facts[0].link.en,
        "https://example.org/mcp#one"
    );
    assert_eq!(
        table.rows[0].facts[0].link.zh,
        "https://example.org/cn/mcp#一"
    );
    assert!(!table.contains_link("https://example.org/cn/mcp#one"));
}

#[test]
fn a_misspelled_or_unknown_key_makes_the_whole_table_unreadable() {
    assert!(KindTable::read(&changed("\"link\"", "\"note\": \"\", \"link\"")).is_none());
    assert!(KindTable::read(&changed("\"digest\"", "\"note\": \"\", \"digest\"")).is_none());
    assert!(
        KindTable::read(&changed(
            "\"name\": { \"en\"",
            "\"name\": { \"note\": \"\", \"en\""
        ))
        .is_none()
    );
}
