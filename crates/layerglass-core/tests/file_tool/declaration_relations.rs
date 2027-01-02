//! Tests the sources and relationships that file-based tools supply to the list, including
//! directories, links, descriptions, connection methods, and both ends of overrides and imports.

use crate::fixtures::Fixture;
use crate::reported::{Reported, declaration, read};
use layerglass_core::PreviewDirectory;
use layerglass_core::model::declaration::{Content, RelationKind, ServerContent};
use layerglass_core::model::{Declaration, Item};

const GLOBAL: &str = ".config/opencode";

/// A skill with a name and description in its front matter.
fn skill(description: &str) -> String {
    format!("---\nname: lint\ndescription: {description}\n---\nbody")
}

/// A declaration in a given file.
fn item<'a>(c: &'a Reported, path: &str, name: &str) -> &'a Item {
    let file = c.files.iter().find(|file| file.path == path).unwrap();
    c.entries(file).find(|item| item.name == name).unwrap()
}

/// The decision for a declaration in a given file.
fn fact<'a>(c: &'a Reported, path: &str, name: &str) -> &'a Declaration {
    declaration(item(c, path, name))
}

/// All relationships for a declaration, with the other endpoint written as "file#name".
fn relations(c: &Reported, path: &str, name: &str) -> Vec<(RelationKind, String)> {
    fact(c, path, name)
        .relations
        .iter()
        .map(|relation| {
            let file = c.files.iter().find(|f| f.id == relation.file).unwrap();
            let other = relation.item.as_ref().map(|id| {
                let found = c.items.iter().find(|item| &item.id == id).unwrap();
                format!("#{}", found.name)
            });
            (
                relation.kind,
                format!("{}{}", file.path, other.unwrap_or_default()),
            )
        })
        .collect()
}

#[test]
fn a_linked_skill_is_marked_but_a_linked_folder_marks_the_group() {
    let f = Fixture::new();
    f.home("dotfiles/one/SKILL.md", &skill("one"));
    f.link(&f.path("dotfiles/one"), &format!("{GLOBAL}/skills/one"));
    f.home(&format!("{GLOBAL}/skills/two/SKILL.md"), &skill("two"));
    let c = read(&f, "OpenCode", None);
    let one = fact(&c, "~/.config/opencode/skills/one/SKILL.md", "one");
    assert_eq!(one.link.as_deref(), Some("~/dotfiles/one/SKILL.md"));
    let folder = one.folder.as_ref().unwrap();
    assert_eq!(folder.path, "~/.config/opencode/skills");
    assert_eq!(folder.link_to, None);
    let two = fact(&c, "~/.config/opencode/skills/two/SKILL.md", "two");
    assert_eq!(two.link, None);

    let f = Fixture::new();
    f.home("dotfiles/skills/one/SKILL.md", &skill("one"));
    f.link(&f.path("dotfiles/skills"), &format!("{GLOBAL}/skills"));
    let c = read(&f, "OpenCode", None);
    let one = fact(&c, "~/.config/opencode/skills/one/SKILL.md", "one");
    assert_eq!(one.link, None);
    let folder = one.folder.as_ref().unwrap();
    assert_eq!(folder.link_to.as_deref(), Some("~/dotfiles/skills"));
}

#[test]
fn descriptions_come_from_the_header_or_the_settings_with_secrets_masked() {
    let f = Fixture::new();
    let key = ["sk-ant-api03-", &"a1B2".repeat(12)].concat();
    f.home(
        &format!("{GLOBAL}/skills/lint/SKILL.md"),
        &skill(&format!("check with {key}")),
    );
    f.home(
        &format!("{GLOBAL}/opencode.json"),
        r#"{"commands":{"ship":{"description":"  release it ","template":"go"},"plain":{"template":"go"}}}"#,
    );
    let c = read(&f, "OpenCode", None);
    let lint = fact(&c, "~/.config/opencode/skills/lint/SKILL.md", "lint");
    let shown = lint.description.as_deref().unwrap();
    assert!(shown.starts_with("check with "));
    assert!(!shown.contains("a1B2"), "{shown}");
    let settings = "~/.config/opencode/opencode.json";
    let ship = fact(&c, settings, "ship");
    assert_eq!(ship.description.as_deref(), Some("release it"));
    // Group items declared in configuration files by file, with no directory attached.
    assert_eq!(ship.folder, None);
    assert_eq!(fact(&c, settings, "plain").description, None);
}

#[test]
fn both_sides_of_an_override_and_an_import_name_each_other() {
    let f = Fixture::new();
    f.home(&format!("{GLOBAL}/skills/lint/SKILL.md"), &skill("one"));
    f.home(".agents/skills/lint/SKILL.md", &skill("two"));
    f.home("repo/.opencode/skills/lint/SKILL.md", &skill("three"));
    f.home("repo/docs/guide.md", "guide");
    f.home("repo/opencode.json", r#"{"instructions":["docs/*.md"]}"#);
    f.home("repo/.git/HEAD", "ref: refs/heads/main\n");
    let grant = PreviewDirectory::open(&f.path("repo"), &f.roots).unwrap();
    let c = read(&f, "OpenCode", Some(&grant));
    let winner = "~/repo/.opencode/skills/lint/SKILL.md";
    let lower = [
        "~/.agents/skills/lint/SKILL.md",
        "~/.config/opencode/skills/lint/SKILL.md",
    ];
    for path in lower {
        assert_eq!(
            relations(&c, path, "lint"),
            [(RelationKind::OverriddenBy, format!("{winner}#lint"))]
        );
    }
    let mut won = relations(&c, winner, "lint");
    won.sort_by(|a, b| a.1.cmp(&b.1));
    assert_eq!(
        won,
        lower.map(|path| (RelationKind::Overrides, format!("{path}#lint")))
    );
    assert_eq!(
        relations(&c, "~/repo/docs/guide.md", "guide.md"),
        [(RelationKind::ImportedBy, "~/repo/opencode.json".to_owned())]
    );
}

#[test]
fn servers_distinguish_written_fields_from_the_default_transport() {
    let f = Fixture::new();
    f.home(
        &format!("{GLOBAL}/opencode.json"),
        r#"{"mcp":{"servers":{
            "docs":{"type":"local","command":["docs"]},
            "team":{"type":"remote","url":"https://example.invalid"}}}}"#,
    );
    f.home(
        ".gemini/config/mcp_config.json",
        r#"{"mcpServers":{"web":{"serverUrl":"https://example.invalid"},"both":{"command":"x","serverUrl":"https://example.invalid"}}}"#,
    );
    let c = read(&f, "OpenCode", None);
    let settings = "~/.config/opencode/opencode.json";
    fn server(row: &Declaration) -> &ServerContent {
        let Some(Content::Server(server)) = &row.content else {
            panic!()
        };
        server
    }
    assert_eq!(
        server(fact(&c, settings, "docs")).transport.as_deref(),
        Some("local")
    );
    assert_eq!(
        server(fact(&c, settings, "team")).transport.as_deref(),
        Some("remote")
    );
    let c = read(&f, "Antigravity CLI", None);
    let servers = "~/.gemini/config/mcp_config.json";
    let web = server(fact(&c, servers, "web"));
    assert_eq!(web.url.as_deref(), Some("https://example.invalid"));
    assert_eq!(web.transport.as_deref(), Some("streamable-http"));
    assert!(web.default_transport);
    let both = server(fact(&c, servers, "both"));
    assert_eq!(both.command.as_deref(), Some("x"));
    assert_eq!(both.url, web.url);
    assert!(both.transport.is_none() && !both.default_transport);
}

#[test]
fn hooks_for_the_same_event_do_not_compete() {
    let f = Fixture::new();
    let hooks =
        r#"{"hooks":{ON"events":{"Stop":[{"hooks":[{"type":"command","command":"check"}]}]}}}"#;
    f.home(".zcode/cli/config.json", &hooks.replace("ON", ""));
    f.home(
        "repo/.zcode/config.json",
        &hooks.replace("ON", r#""enabled":true,"#),
    );
    let grant = PreviewDirectory::open(&f.path("repo"), &f.roots).unwrap();
    let c = read(&f, "ZCode", Some(&grant));
    // The personal event depends on the global switch in the project configuration taking effect.
    // Its relationship points only to that file.
    assert_eq!(
        relations(&c, "~/.zcode/cli/config.json", "Stop"),
        [(
            RelationKind::DependsOn,
            "~/repo/.zcode/config.json".to_owned()
        )]
    );
    assert_eq!(relations(&c, "~/repo/.zcode/config.json", "Stop"), []);
}
