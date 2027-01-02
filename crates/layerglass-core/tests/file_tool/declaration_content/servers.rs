use super::*;
use layerglass_core::model::declaration::ServerContent;

fn server<'a>(c: &'a Reported, name: &str) -> &'a ServerContent {
    let d = row(c, name);
    assert_eq!(d.owner, Some(FieldOwner::McpServer));
    let Some(Content::Server(server)) = &d.content else {
        panic!("{name}")
    };
    server
}

#[test]
fn malformed_and_unused_connection_fields_stay_in_written_order() {
    let f = Fixture::new();
    f.home(
        OC,
        r#"{"mcp":{"servers":{
        "wrong":{"type":123,"command":"run","args":["x"],"url":3,"environment":false,"headers":[]},
        "mixed":{"command":["node",2]},
        "list":{"command":["node","--api-key","fixture-private-key"],"args":["y"]},
        "scalar":false
    }}}"#,
    );
    let c = read(&f, "OpenCode", None);
    let wrong = server(&c, "wrong");
    assert!(
        wrong.transport.is_none()
            && wrong.command.is_none()
            && wrong.env.is_none()
            && wrong.headers.is_none()
            && wrong.url.is_none()
    );
    assert_eq!(
        fields(row(&c, "wrong")),
        ["type", "command", "args", "url", "environment", "headers"]
    );
    assert!(server(&c, "mixed").command.is_none());
    assert_eq!(fields(row(&c, "mixed")), ["command"]);
    assert_eq!(row(&c, "mixed").fields[0].value.entries[1].text, "2");
    assert_eq!(
        server(&c, "list").command.as_deref(),
        Some("node --api-key ••••••••")
    );
    assert_eq!(fields(row(&c, "list")), ["args"]);
    let scalar = setting(&c, "scalar");
    assert_eq!(scalar.doc_key.as_deref(), Some("mcp.servers.<name>"));
    assert_eq!(scalar.value.text, "false");
}

#[test]
fn bad_arguments_and_the_second_environment_are_not_consumed() {
    let f = Fixture::new();
    f.home(
        ZC,
        r#"{"mcp":{"servers":{
        "wrong":{"command":42,"args":["ok"]},
        "mixed":{"command":"tool","args":["x",2],"env":{"A":"first"},"environment":{"B":"second"}},
        "fallback":{"command":"other","environment":{"C":"third"}},"flag":false
    }}}"#,
    );
    let c = read(&f, "ZCode", None);
    assert!(server(&c, "wrong").command.is_none());
    assert_eq!(fields(row(&c, "wrong")), ["command", "args"]);
    let mixed = server(&c, "mixed");
    assert_eq!(mixed.command.as_deref(), Some("tool"));
    assert_eq!(
        mixed.env.as_ref().unwrap().entries[0].name.as_deref(),
        Some("A")
    );
    assert_eq!(fields(row(&c, "mixed")), ["args", "environment"]);
    assert_eq!(row(&c, "mixed").fields[0].value.entries[1].text, "2");
    assert_eq!(
        row(&c, "mixed").fields[1].value.entries[0].name.as_deref(),
        Some("B")
    );
    assert_eq!(
        server(&c, "fallback").env.as_ref().unwrap().entries[0]
            .name
            .as_deref(),
        Some("C")
    );
    assert!(row(&c, "fallback").fields.is_empty());
    let Some(Content::Value(value)) = &row(&c, "flag").content else {
        panic!()
    };
    assert_eq!(value.text, "false");
}

#[test]
fn alternate_transport_and_address_apply_only_when_the_first_key_is_absent() {
    let f = Fixture::new();
    f.home(
        ".gemini/config/mcp_config.json",
        r#"{"mcpServers":{
        "both":{"serverUrl":"https://first.test","url":"https://second.test","type":"http"},
        "fallback":{"url":"https://fallback.test"}}}"#,
    );
    let c = read(&f, "Antigravity CLI", None);
    assert_eq!(
        server(&c, "both").url.as_deref(),
        Some("https://first.test")
    );
    assert_eq!(fields(row(&c, "both")), ["url", "type"]);
    assert_eq!(
        server(&c, "fallback").url.as_deref(),
        Some("https://fallback.test")
    );
    f.home(OW, "{mcp:{servers:{demo:{type:'stdio',command:'run'}}}}");
    let c = read(&f, "OpenClaw", None);
    assert_eq!(server(&c, "demo").transport.as_deref(), Some("stdio"));
    assert!(row(&c, "demo").fields.is_empty());
}

#[test]
fn implicit_transport_is_distinct_from_an_explicit_or_malformed_choice() {
    for (name, file, host, expected) in [
        ("Kimi Code", ".kimi-code/mcp.json", "url", "http"),
        ("OpenClaw", OW, "url", "sse"),
        ("ZCode", ZC, "url", "http"),
        (
            "Antigravity CLI",
            ".gemini/config/mcp_config.json",
            "serverUrl",
            "streamable-http",
        ),
    ] {
        let f = Fixture::new();
        let list =
            json!({"local":{"command":"sample"},"remote":{(host):"https://example.invalid/mcp"}});
        let doc = if [OW, ZC].contains(&file) {
            json!({"mcp":{"servers":list}})
        } else {
            json!({"mcpServers":list})
        };
        f.home(file, &doc.to_string());
        let c = read(&f, name, None);
        for (key, kind) in [("local", "stdio"), ("remote", expected)] {
            let value = json!(server(&c, key));
            assert_eq!(value["transport"], kind, "{name} {key}");
            assert_eq!(value["defaultTransport"], true);
        }
    }
    let f = Fixture::new();
    f.home(".kimi-code/mcp.json",r#"{"mcpServers":{"valid":{"url":"https://example.invalid","transport":"sse"},"invalid":{"url":"https://example.invalid","transport":4},"both":{"command":"node","url":"https://example.invalid"}}}"#);
    let c = read(&f, "Kimi Code", None);
    assert_eq!(server(&c, "valid").transport.as_deref(), Some("sse"));
    assert_ne!(json!(server(&c, "valid"))["defaultTransport"], true);
    assert!(server(&c, "invalid").transport.is_none());
    assert!(server(&c, "both").transport.is_none());
}

#[test]
fn an_undocumented_default_stays_unknown() {
    let f = Fixture::new();
    f.home(OC, r#"{"mcp":{"servers":{"local":{"command":["run"]},"remote":{"url":"https://example.invalid"}}}}"#);
    let c = read(&f, "OpenCode", None);
    for key in ["local", "remote"] {
        assert!(server(&c, key).transport.is_none());
    }
}
