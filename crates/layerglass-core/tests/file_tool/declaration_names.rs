use crate::fixtures::Fixture;
use crate::reported::{declaration, read};
use layerglass_core::PreviewDirectory;
use serde_json::json;

#[test]
fn names_keep_punctuation_and_only_mask_secrets() {
    let f = Fixture::new();
    let names = [
        "@scope/x",
        "Bash(git *)",
        "~/skills",
        "校对，中文！",
        "cli-sk-fake012345678901234567890",
        "https://user:fixture-password@example.org/",
    ];
    let servers: serde_json::Map<_, _> = names
        .into_iter()
        .map(|name| (name.to_owned(), json!({"type":"local","command":["demo"]})))
        .collect();
    f.home(
        ".config/opencode/opencode.json",
        &json!({"mcp":{"servers":servers}}).to_string(),
    );
    let c = read(&f, "OpenCode", None);
    let actual: Vec<_> = c.items.iter().map(|i| i.name.as_str()).collect();
    for name in [
        "@scope/x",
        "Bash(git *)",
        "~/skills",
        "校对，中文！",
        "cli-••••••••",
        "https://user:••••••••@example.org/",
    ] {
        assert!(actual.contains(&name), "{name} {actual:?}");
    }
    let text = json!(c.scan.report()).to_string();
    assert!(!text.contains("fixture-password") && !text.contains("sk-fake"));
}

#[test]
fn an_overridden_server_links_to_the_correct_scoped_name() {
    let f = Fixture::new();
    let config = r#"{"mcp":{"servers":{"@one/x":{"type":"local","command":["first"]},"@two/x":{"type":"local","command":["second"]}}}}"#;
    f.home(".config/opencode/opencode.json", config);
    f.home("repo/opencode.json", config);
    let preview = PreviewDirectory::open(&f.path("repo"), &f.roots).unwrap();
    let c = read(&f, "OpenCode", Some(&preview));
    assert_eq!(c.items.len(), 4);
    for item in &c.items {
        let links = &declaration(item).relations;
        assert_eq!(links.len(), 1);
        let other = links[0].item.as_ref().unwrap();
        let target = c.items.iter().find(|i| i.id == *other).unwrap();
        assert_eq!(target.name, item.name);
        assert_ne!(target.file, item.file);
    }
}

#[test]
fn a_markdown_name_with_punctuation_is_not_replaced_by_the_file_name() {
    let f = Fixture::new();
    f.home(
        ".config/opencode/agents/file.md",
        "---\nname: 代码审查，快速版\ndescription: review\n---\nBody",
    );
    let c = read(&f, "OpenCode", None);
    assert_eq!(c.items[0].name, "代码审查，快速版");
    assert!(
        !declaration(&c.items[0])
            .fields
            .iter()
            .any(|field| field.name == "name")
    );
}
