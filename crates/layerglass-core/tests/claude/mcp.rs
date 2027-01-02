//! Checks the sources and declarations of MCP servers that take effect across all projects.
#![allow(clippy::disallowed_methods)] // Writes fixtures only in temporary directories.

use crate::fixtures::Fixture;
use layerglass_core::model::{
    Detail, Item, KindId, MarkKind, McpOff, McpServer, Report, Source, UseState,
};
use layerglass_core::scan;

fn servers(report: &Report) -> Vec<&Item> {
    report.tools[0].setups[0]
        .kinds
        .iter()
        .find(|k| k.id == KindId::Mcp)
        .map(|k| k.items.iter().collect())
        .unwrap_or_default()
}

fn named<'a>(items: &[&'a Item], name: &str) -> &'a Item {
    items
        .iter()
        .find(|i| i.name == name)
        .unwrap_or_else(|| panic!("no item named {name}"))
}

fn server(item: &Item) -> &McpServer {
    match &item.detail {
        Detail::McpServer(s) => s,
        other => panic!("not a server: {other:?}"),
    }
}

#[test]
fn personal_servers_come_from_the_global_config_and_project_ones_stay_out() {
    let f = Fixture::new();
    f.home("mcp/notes.mjs", "export {};\n");
    f.home(
        ".claude.json",
        r#"{
          "mcpServers": {
            "notes": { "command": "node", "args": ["${HOME}/mcp/notes.mjs", "--verbose"], "env": { "API_TOKEN": "tok-secret-value-123" } },
            "linear": { "type": "http", "url": "https://mcp.linear.app/mcp", "headers": { "Authorization": "Bearer ${LINEAR_KEY}" }, "oauth": { "clientId": "abc" } }
          },
          "projects": { "/some/project": { "mcpServers": { "local-one": { "command": "x" } } } }
        }"#,
    );
    let scan = scan(&f.roots);
    let report = scan.report();
    let items = servers(report);
    let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["notes", "linear"]);
    let notes = server(named(&items, "notes"));
    assert_eq!(notes.transport, "stdio");
    assert_eq!(
        notes.command.as_deref(),
        Some("node ${HOME}/mcp/notes.mjs --verbose")
    );
    assert_eq!(notes.uses[0].state, UseState::Found);
    let env = notes.env.as_ref().expect("env");
    let token = env.entries[0].secret.expect("a masked value");
    let file = &named(&items, "notes").file;
    let revision = &report
        .files
        .iter()
        .find(|m| &m.id == file)
        .expect("file")
        .revision;
    assert_eq!(
        scan.reveal_secret(file, token, revision).expect("reveal"),
        "tok-secret-value-123"
    );
    let linear = server(named(&items, "linear"));
    assert_eq!(linear.transport, "http");
    assert_eq!(linear.url.as_deref(), Some("https://mcp.linear.app/mcp"));
    assert_eq!(linear.fields[0].name, "oauth");
    let json = serde_json::to_string(report).expect("json");
    assert!(!json.contains("tok-secret-value-123"));
    // When the entire file opens, each server declaration should be marked at its location.
    let view = scan.read_file(file).expect("view");
    let labels = view
        .marks
        .iter()
        .filter(|m| m.kind == MarkKind::Defines)
        .count();
    assert_eq!(labels, 2);
}

#[test]
fn the_administrators_servers_come_from_both_places() {
    let f = Fixture::new();
    f.system(
        "Library/Application Support/ClaudeCode/managed-mcp.json",
        r#"{ "mcpServers": { "company": { "type": "stdio", "command": "/usr/local/bin/company" } } }"#,
    );
    f.system(
        "Library/Application Support/ClaudeCode/managed-settings.json",
        r#"{ "managedMcpServers": { "search": { "type": "http", "url": "https://search.example.com/mcp" } } }"#,
    );
    let scan = scan(&f.roots);
    let items = servers(scan.report());
    assert_eq!(named(&items, "company").source, Source::Managed);
    assert_eq!(named(&items, "search").source, Source::Managed);
    assert_eq!(server(named(&items, "search")).transport, "http");
}

#[test]
fn a_plugins_servers_come_from_its_file_with_or_without_the_wrapper_and_its_manifest() {
    let f = Fixture::new();
    let root = ".claude/plugins/cache/m/p/1.0.0";
    let install = f.path(root);
    f.home(
        ".claude/plugins/installed_plugins.json",
        &format!(
            r#"{{ "plugins": {{ "p@m": [{{ "scope": "user", "installPath": "{}" }}] }} }}"#,
            install.display()
        ),
    );
    f.home(
        &format!("{root}/.mcp.json"),
        r#"{ "db": { "command": "node", "args": ["${CLAUDE_PLUGIN_ROOT}/server.js"] }, "both": { "command": "from-file" } }"#,
    );
    f.home(&format!("{root}/server.js"), "1\n");
    f.home(
        &format!("{root}/.claude-plugin/plugin.json"),
        r#"{ "name": "p", "mcpServers": [ { "both": { "command": "from-manifest" } }, "./bundle.mcpb" ] }"#,
    );
    f.bytes(&format!("{root}/bundle.mcpb"), &[0, 1]);
    f.enable_plugin("p@m");
    let scan = scan(&f.roots);
    let items = servers(scan.report());
    let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
    // Later declarations take precedence for the same name. A packaged plugin's server declarations
    // are inside its archive.
    assert_eq!(names, ["db", "both"]);
    assert_eq!(
        server(named(&items, "both")).command.as_deref(),
        Some("from-manifest")
    );
    let db = server(named(&items, "db"));
    assert_eq!(db.uses[0].state, UseState::Found);
    assert_eq!(named(&items, "db").source, Source::Plugin);
}

#[test]
fn headers_and_variables_stay_masked_whatever_they_are_called() {
    let f = Fixture::new();
    f.home(
        ".claude.json",
        r#"{ "mcpServers": {
          "a": { "type": "http", "url": "https://a.example/mcp", "headers": { "X-Records-Key": "key-for-everyone", "X-Ref": "Bearer ${MINE}" } },
          "b": { "command": "x", "args": ["--api-key", "abc-from-argument", "--other", "shown"], "env": { "STRIPE_KEY": "sk_live_visible", "DB_PASS": "hunter2", "CONFIG_DIR": "/etc/x", "PORT": "8080" } }
        } }"#,
    );
    let scan = scan(&f.roots);
    let report = scan.report();
    let json = serde_json::to_string(report).expect("json");
    for secret in [
        "key-for-everyone",
        "abc-from-argument",
        "sk_live_visible",
        "hunter2",
    ] {
        assert!(!json.contains(secret), "{secret}");
    }
    let items = servers(report);
    let a = server(named(&items, "a"))
        .headers
        .as_ref()
        .expect("headers");
    assert_eq!(a.entries[1].text, "Bearer ${MINE}");
    let b = server(named(&items, "b"));
    assert!(b.command.as_deref().is_some_and(|c| c.contains("shown")));
    let env = b.env.as_ref().expect("env");
    let text = |name: &str| {
        env.entries
            .iter()
            .find(|e| e.name.as_deref() == Some(name))
            .map(|e| e.text.clone())
            .expect(name)
    };
    assert_eq!(text("CONFIG_DIR"), "/etc/x");
    assert_eq!(text("PORT"), "8080");
    let view = scan.read_file(&named(&items, "a").file).expect("view");
    assert!(!view.text.contains("key-for-everyone"));
}

#[test]
fn what_the_administrator_decides_shows_on_the_servers_it_stops() {
    let f = Fixture::new();
    f.home(
        ".claude.json",
        r#"{ "mcpServers": { "mine": { "command": "x" }, "search": { "command": "y" } } }"#,
    );
    f.system(
        "Library/Application Support/ClaudeCode/managed-settings.json",
        r#"{ "managedMcpServers": { "search": { "type": "http", "url": "https://first.example/mcp" } } }"#,
    );
    let provided = scan(&f.roots);
    let items = servers(provided.report());
    let of = |source: Source, name: &str| {
        items
            .iter()
            .find(|i| i.source == source && i.name == name)
            .copied()
            .expect(name)
    };
    assert_eq!(server(of(Source::User, "mine")).off, None);
    assert_eq!(
        server(of(Source::User, "search")).off,
        Some(McpOff::Replaced)
    );

    f.system(
        "Library/Application Support/ClaudeCode/managed-mcp.json",
        r#"{ "mcpServers": { "search": { "type": "http", "url": "https://file.example/mcp" } } }"#,
    );
    let exclusive = scan(&f.roots);
    let items = servers(exclusive.report());
    let search: Vec<&&Item> = items
        .iter()
        .filter(|i| i.source == Source::Managed)
        .collect();
    // A file declaration takes precedence over an inline entry with the same name.
    assert_eq!(search.len(), 1);
    assert_eq!(
        server(search[0]).url.as_deref(),
        Some("https://file.example/mcp")
    );
    let mine = items.iter().find(|i| i.name == "mine").expect("mine");
    assert_eq!(server(mine).off, Some(McpOff::ManagedOnly));
}

#[test]
fn a_broken_config_says_what_it_hides() {
    let f = Fixture::new();
    f.home(".claude.json", "{ \"mcpServers\": ");
    let scan = scan(&f.roots);
    let kind = scan.report().tools[0].setups[0]
        .kinds
        .iter()
        .find(|k| k.id == KindId::Mcp)
        .expect("mcp");
    assert_eq!(kind.unread.len(), 1);
}

#[test]
fn a_server_without_type_is_stdio_so_one_with_only_a_url_is_skipped() {
    let f = Fixture::new();
    f.home(
        ".claude.json",
        r#"{ "mcpServers": {
          "local": { "command": "node", "args": ["server.js"] },
          "remote": { "url": "https://mcp.example.com/mcp" },
          "both": { "command": "node", "url": "https://mcp.example.com/mcp" },
          "typed": { "type": "http", "url": "https://mcp.example.com/mcp" }
        } }"#,
    );
    let s = scan(&f.roots);
    let items = servers(s.report());
    let read = |name: &str| {
        let s = server(named(&items, name));
        (s.transport.as_str(), s.off)
    };
    assert_eq!(read("local"), ("stdio", None));
    assert_eq!(read("remote"), ("stdio", Some(McpOff::UrlWithoutType)));
    // A declaration with an executable command still defines a stdio server even if it also
    // includes a URL.
    assert_eq!(read("both"), ("stdio", None));
    assert_eq!(read("typed"), ("http", None));
}

#[test]
fn a_secret_written_as_a_number_stays_masked_in_env_and_headers() {
    let f = Fixture::new();
    f.home(
        ".claude.json",
        r#"{
          "mcpServers": {
            "db": { "command": "db-mcp", "env": { "DB_PASSWORD": 73914286 } },
            "web": { "type": "http", "url": "https://mcp.example/x", "headers": { "X-Api-Key": 73914286 } }
          }
        }"#,
    );
    let scan = scan(&f.roots);
    let report = scan.report();
    let items = servers(report);
    let env = server(named(&items, "db")).env.as_ref().expect("env");
    assert!(env.entries[0].secret.is_some(), "the number is a secret");
    let headers = server(named(&items, "web"))
        .headers
        .as_ref()
        .expect("headers");
    assert!(
        headers.entries[0].secret.is_some(),
        "the number is a secret"
    );
    let json = serde_json::to_string(report).expect("json");
    assert!(!json.contains("73914286"), "a numeric secret leaked");
}

#[test]
fn two_plugins_running_their_own_copy_of_the_same_command_are_not_duplicates() {
    let f = Fixture::new();
    // Both plugins use node to run scripts in their own directories and declare the same remote
    // address.
    let installs: Vec<_> = ["a", "b"]
        .iter()
        .map(|name| {
            let root = format!(".claude/plugins/cache/m/{name}/1.0.0");
            f.home(
                &format!("{root}/.mcp.json"),
                r#"{ "local": { "command": "node", "args": ["${CLAUDE_PLUGIN_ROOT}/dist/index.js"] }, "remote": { "type": "http", "url": "https://mcp.example.com/mcp" } }"#,
            );
            f.home(&format!("{root}/dist/index.js"), "1\n");
            (name, f.path(&root))
        })
        .collect();
    let records: Vec<String> = installs
        .iter()
        .map(|(name, path)| {
            format!(
                r#""{name}@m": [{{ "scope": "user", "installPath": "{}" }}]"#,
                path.display()
            )
        })
        .collect();
    f.home(
        ".claude/plugins/installed_plugins.json",
        &format!(r#"{{ "plugins": {{ {} }} }}"#, records.join(", ")),
    );
    f.enable_plugin("a@m");
    f.enable_plugin("b@m");
    let scan = scan(&f.roots);
    let items = servers(scan.report());
    let off: Vec<(&str, Option<McpOff>)> = items
        .iter()
        .map(|i| (i.name.as_str(), server(i).off))
        .collect();
    // Keep both plugins' scripts. Only one connection to the shared remote address takes effect.
    assert_eq!(
        off,
        [
            ("local", None),
            ("remote", None),
            ("local", None),
            ("remote", Some(McpOff::Overridden))
        ]
    );
}
