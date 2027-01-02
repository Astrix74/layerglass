use super::*;

impl SettingsTable {
    pub(crate) fn keys(&self) -> impl Iterator<Item = &Key> {
        self.keys.values().flatten()
    }
}

#[test]
fn literal_parents_beat_placeholders_and_keys_can_have_children() {
    let keys = ["mcp.<name>", "mcp.timeout.startup", "mcp.servers.<name>", "warming.interval", "warming", "skills.config[].path", "a.<name>.x", "a.b.<name>"].map(|key| serde_json::json!({"key": key,"topic":null,"en":"Example","zh":"示例","source":"123"}));
    let table = SettingsTable::read(
        &serde_json::json!({"checked":"2026-01-01","topics":[],"keys":keys}).to_string(),
    )
    .unwrap();
    for (path, expected) in [
        ("mcp.timeout", None),
        ("mcp.servers", None),
        ("mcp.timeout.startup", Some("mcp.timeout.startup")),
        ("mcp.servers.docs", Some("mcp.servers.<name>")),
        ("mcp.docs", Some("mcp.<name>")),
        ("warming", Some("warming")),
        ("warming.interval", Some("warming.interval")),
        ("skills.config.path", Some("skills.config[].path")),
        ("a.b.x", Some("a.b.<name>")),
    ] {
        let names = path.split('.').collect::<Vec<_>>();
        assert_eq!(
            table.find(&names).map(|k| k.written.as_str()),
            expected,
            "{path}"
        );
    }
    assert!(table.has_keys_under(&["warming"]));
    assert!(table.has_keys_under(&["mcp", "timeout"]));
}
