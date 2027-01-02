//! Tests how servers from three sources merge and when project files require trust.
use super::*;

/// The personal file.
const USER: &str = "~/.kimi-code/mcp.json";
/// The shared file at the repository root.
const SHARED: &str = "~/repo/.mcp.json";
/// The project file in the current directory.
const PROJECT: &str = "~/repo/.kimi-code/mcp.json";
/// The project must be trusted first.
const TRUST: (&str, &str, Option<&str>) = ("Unconfirmed", "Trust required", None);

/// A file declaring the given servers.
fn servers(text: &str) -> String {
    format!(r#"{{"mcpServers":{text}}}"#)
}

#[test]
fn project_servers_wait_for_trust_and_leave_personal_ones_in_use() {
    let f = Fixture::new();
    f.home(
        ".kimi-code/mcp.json",
        &servers(r#"{"docs":{"command":"a"}}"#),
    );
    let own = servers(r#"{"docs":{"command":"b"},"new":{"url":"https://example.org"}}"#);
    f.home("repo/.kimi-code/mcp.json", &own);
    let c = project(&f);
    // The personal server stays in use and the project server with the same name remains visible.
    assert_eq!(
        result(&c, USER, "docs"),
        ("Selected", "Declared here", Some(PROJECT))
    );
    assert_eq!(
        result(&c, PROJECT, "docs"),
        ("Unconfirmed", "Trust required", Some(USER))
    );
    assert_eq!(result(&c, PROJECT, "new"), TRUST);

    // Records for other projects have no effect and don't appear in the list.
    trust(&f, "elsewhere");
    let c = project(&f);
    assert_eq!(result(&c, PROJECT, "new"), TRUST);
    assert!(
        !c.files
            .iter()
            .any(|file| file.path.contains("workspace-trust"))
    );

    trust(&f, "repo");
    let c = project(&f);
    assert_eq!(
        result(&c, USER, "docs"),
        ("Overridden", "Higher priority", Some(PROJECT))
    );
    assert_eq!(
        result(&c, PROJECT, "docs"),
        ("Selected", "Higher priority", Some(USER))
    );
    assert_eq!(result(&c, PROJECT, "new"), HERE);
}

#[test]
fn trust_belongs_to_the_opened_folder_or_can_be_turned_off() {
    let f = Fixture::new();
    f.home("repo/.git/HEAD", "ref: refs/heads/main");
    f.home("repo/.mcp.json", &servers(r#"{"docs":{"command":"a"}}"#));
    trust(&f, "repo");
    f.home("repo/app/README.md", "");
    // The record names the directory where Kimi started, which differs from the repository root.
    assert_eq!(result(&project_at(&f, "repo/app"), SHARED, "docs"), TRUST);
    trust(&f, "repo/app");
    assert_eq!(result(&project_at(&f, "repo/app"), SHARED, "docs"), HERE);

    let f = Fixture::new();
    f.home("repo/.mcp.json", &servers(r#"{"docs":{"command":"a"}}"#));
    f.home(
        ".kimi-code/config.toml",
        "[workspace]\nrequire_trust = false\n",
    );
    assert_eq!(result(&project(&f), SHARED, "docs"), HERE);
}

#[test]
fn the_working_folder_beats_the_repository_root() {
    let f = Fixture::new();
    f.home("repo/.git/HEAD", "ref: refs/heads/main");
    f.home("repo/.mcp.json", &servers(r#"{"docs":{"command":"a"}}"#));
    f.home(
        "repo/.kimi-code/mcp.json",
        &servers(r#"{"root":{"command":"a"}}"#),
    );
    f.home(
        "repo/app/.mcp.json",
        &servers(r#"{"near":{"command":"a"}}"#),
    );
    f.home(
        "repo/app/.kimi-code/mcp.json",
        &servers(r#"{"docs":{"command":"b"}}"#),
    );
    trust(&f, "repo/app");
    let c = project_at(&f, "repo/app");
    let near = "~/repo/app/.kimi-code/mcp.json";
    assert_eq!(
        result(&c, SHARED, "docs"),
        ("Overridden", "Higher priority", Some(near))
    );
    assert_eq!(
        result(&c, near, "docs"),
        ("Selected", "Higher priority", Some(SHARED))
    );
    // Look for `.mcp.json` only at the repository root and `.kimi-code/mcp.json` only in the
    // current directory.
    assert!(!registered(&c, "~/repo/app/.mcp.json"));
    assert!(!registered(&c, PROJECT));
}

#[test]
fn a_partial_entry_adjusts_the_connection_below_it() {
    let f = Fixture::new();
    trust(&f, "repo");
    f.home(
        ".kimi-code/mcp.json",
        &servers(r#"{"docs":{"command":"secret-command"},"api":{"url":"https://example.org","enabled":false}}"#),
    );
    f.home(
        "repo/.kimi-code/mcp.json",
        &servers(r#"{"docs":{"enabled":false},"api":{"enabledTools":["search"]}}"#),
    );
    let c = project(&f);
    let docs = fact(&c, PROJECT, "docs");
    assert_eq!(
        (docs.state, docs.reason),
        (State::Disabled, Reason::InheritedConnection)
    );
    // Inherit the lower layer's switch when this layer omits it.
    let api = fact(&c, PROJECT, "api");
    assert_eq!(
        (api.state, api.reason),
        (State::Disabled, Reason::InheritedConnection)
    );
    assert_eq!(fact(&c, USER, "docs").state, State::Overridden);
    use layerglass_core::model::declaration::Content;
    let Some(Content::Server(personal)) = &fact(&c, USER, "docs").content else {
        panic!()
    };
    let Some(Content::Server(project)) = &docs.content else {
        panic!()
    };
    assert_eq!(personal.command.as_deref(), Some("secret-command"));
    assert!(project.command.is_none());
}

#[test]
fn one_wrong_file_stops_every_personal_and_project_server() {
    let f = Fixture::new();
    trust(&f, "repo");
    f.home(
        ".kimi-code/mcp.json",
        &servers(r#"{"docs":{"command":"a"}}"#),
    );
    // An entry that changes only the switch can't include request headers.
    f.home(
        "repo/.kimi-code/mcp.json",
        &servers(r#"{"good":{"command":"b"},"docs":{"enabled":false,"headers":{}}}"#),
    );
    let c = project(&f);
    assert_eq!(result(&c, PROJECT, "docs").0, "Invalid");
    assert_eq!(result(&c, PROJECT, "good"), BESIDE_WRONG);
    assert_eq!(
        result(&c, USER, "docs"),
        ("Disabled", "Invalid sibling", Some(PROJECT))
    );

    // The same applies to syntax errors. An empty file isn't an error.
    f.home("repo/.kimi-code/mcp.json", "{");
    let c = project(&f);
    assert_eq!(result(&c, PROJECT, "mcp.json").0, "Invalid");
    assert_eq!(
        result(&c, USER, "docs"),
        ("Disabled", "Invalid sibling", Some(PROJECT))
    );
    f.home("repo/.kimi-code/mcp.json", " \n");
    let c = project(&f);
    assert_eq!(result(&c, PROJECT, "mcp.json"), ("Disabled", "Empty", None));
    assert_eq!(result(&c, USER, "docs"), HERE);
}

#[test]
fn an_untrusted_project_file_cannot_break_personal_servers() {
    let f = Fixture::new();
    f.home(
        ".kimi-code/mcp.json",
        &servers(r#"{"docs":{"command":"a"}}"#),
    );
    f.home("repo/.kimi-code/mcp.json", "{");
    let c = project(&f);
    assert_eq!(result(&c, USER, "docs"), HERE);
    assert_eq!(result(&c, PROJECT, "mcp.json").0, "Invalid");
}

#[test]
fn an_adjustment_needs_a_connection_unless_a_plugin_may_provide_it() {
    let f = Fixture::new();
    f.home(
        ".kimi-code/mcp.json",
        &servers(r#"{"docs":{"enabled":true},"plugin-kit:docs":{"enabled":true}}"#),
    );
    let missing = ("Invalid", "Missing connection", None);
    let c = personal(&f);
    assert_eq!(result(&c, USER, "docs"), missing);
    assert_eq!(result(&c, USER, "plugin-kit:docs"), missing);
    // A plugin installed outside the scan scope might supply this server. Plugins can't supply
    // servers with ordinary names.
    f.home(
        ".kimi-code/plugins/installed.json",
        r#"{"version":1,"plugins":[{"id":"kit","root":"/x","enabled":true}]}"#,
    );
    let c = personal(&f);
    assert_eq!(result(&c, USER, "docs"), missing);
    assert_eq!(
        result(&c, USER, "plugin-kit:docs"),
        ("Unconfirmed", "Incomplete source", Some(INSTALLED))
    );
    // Disabled plugins provide no servers.
    f.home(
        ".kimi-code/plugins/installed.json",
        r#"{"version":1,"plugins":[{"id":"kit","root":"/x","enabled":false}]}"#,
    );
    assert_eq!(result(&personal(&f), USER, "plugin-kit:docs"), missing);
}

#[test]
fn connection_formats_are_checked() {
    let f = Fixture::new();
    for (entry, valid) in [
        (r#"{"command":"a","args":["x"],"env":{"A":"b"}}"#, true),
        (
            r#"{"transport":"sse","url":"https://example.org/sse"}"#,
            true,
        ),
        (r#"{"url":"https://example.org","auth":"oauth"}"#, true),
        (r#"{"command":"a","future":1}"#, true),
        (r#"{"command":""}"#, false),
        (r#"{"url":"example.org"}"#, false),
        (
            r#"{"transport":"stdio","url":"https://example.org"}"#,
            false,
        ),
        (r#"{"command":"a","args":"x"}"#, false),
        (r#"{"command":"a","startupTimeoutMs":0}"#, false),
        (r#"{"transport":"pipe","command":"a"}"#, false),
    ] {
        f.home(
            ".kimi-code/mcp.json",
            &servers(&format!(r#"{{"docs":{entry}}}"#)),
        );
        let expected = if valid { HERE } else { WRONG };
        assert_eq!(result(&personal(&f), USER, "docs"), expected, "{entry}");
    }
}

#[test]
fn blank_mcp_files_do_not_reject_neighboring_servers_or_report_syntax_errors() {
    for text in ["", "  \n", &" ".repeat(8192)] {
        let f = Fixture::new();
        f.home(".kimi-code/mcp.json", text);
        f.home(".kimi-code/plugins/installed.json", text);
        f.home("repo/.mcp.json", &servers(r#"{"docs":{"command":"demo"}}"#));
        f.home("repo/.kimi-code/mcp.json", text);
        trust(&f, "repo");
        let grant = PreviewDirectory::open(&f.path("repo"), &f.roots).unwrap();
        let c = read(&f, "Kimi Code", Some(&grant));
        let files = &c.files;
        let meta = |path: &str| files.iter().find(|file| file.path == path).unwrap();
        for path in [USER, PROJECT] {
            let file = meta(path);
            assert_eq!(file.error, None);
            let view = c.scan.read_file(&file.id).unwrap();
            assert!(
                !view
                    .marks
                    .iter()
                    .any(|m| m.kind == layerglass_core::model::MarkKind::Error)
            );
        }
        assert_eq!(
            meta(INSTALLED).error.as_ref().unwrap().code,
            layerglass_core::model::ParseErrorCode::Empty
        );
        assert_eq!(result(&c, SHARED, "docs"), HERE);
        f.home("repo/.mcp.json", text);
        let c = read(&f, "Kimi Code", Some(&grant));
        let file = c.files.iter().find(|file| file.path == SHARED).unwrap();
        assert_eq!(file.error, None);
        let view = c.scan.read_file(&file.id).unwrap();
        assert!(
            !view
                .marks
                .iter()
                .any(|m| m.kind == layerglass_core::model::MarkKind::Error)
        );
    }
}

#[test]
fn a_repository_server_uses_the_directory_of_its_file() {
    let f = Fixture::new();
    f.home(
        ".kimi-code/config.toml",
        "[workspace]\nrequire_trust=false\n",
    );
    f.home("repo/.git/HEAD", "ref: refs/heads/main\n");
    f.home(
        "repo/.mcp.json",
        &servers(r#"{"svc":{"command":"node","args":["./svc.js"]}}"#),
    );
    f.home("repo/svc.js", "root");
    f.home("repo/sub/svc.js", "sub");
    let c = project_at(&f, "repo/sub");
    let usage = &fact(&c, SHARED, "svc").uses[0];
    assert_eq!(usage.text, "~/repo/svc.js");
    assert!(usage.file.is_some());
}
