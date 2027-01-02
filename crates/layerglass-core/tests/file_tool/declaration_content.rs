#[path = "declaration_content/commands.rs"]
mod commands;
#[path = "declaration_content/files.rs"]
mod files;
#[path = "declaration_content/folders.rs"]
mod folders;
#[path = "declaration_content/hooks.rs"]
mod hooks;
#[path = "declaration_content/servers.rs"]
mod servers;

use crate::fixtures::Fixture;
use crate::reported::{Reported, declaration, read};
use layerglass_core::model::{
    ConfigDomain, Declaration, FieldOwner, Item, Shape,
    declaration::{Content, SettingContent},
};
use serde_json::json;

const OC: &str = ".config/opencode/opencode.json";
const OW: &str = ".openclaw/openclaw.json";
const ZC: &str = ".zcode/cli/config.json";
const AG: &str = ".gemini/antigravity-cli/settings.json";

fn item<'a>(c: &'a Reported, name: &str) -> &'a Item {
    c.items
        .iter()
        .find(|i| i.name == name)
        .unwrap_or_else(|| panic!("missing {name}"))
}

fn row<'a>(c: &'a Reported, name: &str) -> &'a Declaration {
    declaration(item(c, name))
}

fn setting<'a>(c: &'a Reported, name: &str) -> &'a SettingContent {
    let Some(Content::Setting(setting)) = &row(c, name).content else {
        panic!("{name}")
    };
    setting
}

fn fields(d: &Declaration) -> Vec<&str> {
    d.fields.iter().map(|field| field.name.as_str()).collect()
}

#[test]
fn documented_setting_and_server_fields_are_in_the_report() {
    let f = Fixture::new();
    f.home(OC, r#"{"model":"model-a","mcp":{"servers":{"docs":{"type":"local","command":["node","index.js"],"timeout":100}}}}"#);
    let c = read(&f, "OpenCode", None);
    let config = json!(row(&c, "model"));
    assert_eq!(config["content"]["k"], "setting");
    assert_eq!(config["content"]["docKey"], "model");
    assert_eq!(config["content"]["topic"], "models");
    assert_eq!(config["content"]["value"]["text"], "model-a");
    assert!(config.get("fields").is_none() && config.get("owner").is_none());
    let server = json!(row(&c, "docs"));
    assert!(server.get("transport").is_none());
    assert_eq!(server["content"]["transport"], "local");
    assert_eq!(server["content"]["k"], "server");
    assert_eq!(server["content"]["command"], "node index.js");
    assert_eq!(server["owner"], "mcpServer");
    assert_eq!(server["fields"][0]["name"], "timeout");
}

#[test]
fn each_tool_keeps_mcp_fields_in_the_report() {
    for (tool, file, wrapper) in [
        ("OpenCode", OC, "mcp"),
        ("ZCode", ZC, "mcp"),
        ("OpenClaw", OW, "mcp"),
        ("Kimi Code", ".kimi-code/mcp.json", "mcpServers"),
        (
            "Antigravity CLI",
            ".gemini/config/mcp_config.json",
            "mcpServers",
        ),
    ] {
        let f = Fixture::new();
        let mut local = json!({"command":"node","args":["index.js","a b"],"env":{"API_KEY":"fixture-private-key"},"enabled":true});
        let mut remote = json!({"url":"https://example.org/mcp","headers":{"Authorization":"fixture-private-key"}});
        match tool {
            "OpenCode" => {
                local = json!({"command":["node","index.js","a b"],"type":"local","environment":{"API_KEY":"fixture-private-key"},"enabled":true});
                remote["type"] = json!("remote");
            }
            "ZCode" => {
                local["type"] = json!("stdio");
                remote["type"] = json!("http");
            }
            "Antigravity CLI" => {
                remote["serverUrl"] = remote.as_object_mut().unwrap().remove("url").unwrap();
            }
            _ => {
                local["transport"] = json!("stdio");
                remote["transport"] = json!("sse");
            }
        }
        let mut servers = json!({"local":local,"remote":remote});
        if wrapper == "mcp" {
            servers = json!({"servers":servers});
        }
        f.home(file, &json!({wrapper:servers}).to_string());
        let c = read(&f, tool, None);
        let local = json!(row(&c, "local"));
        let remote = json!(row(&c, "remote"));
        let (kind, other) = match tool {
            "OpenCode" => (Some("local"), Some("remote")),
            "Antigravity CLI" => (Some("stdio"), Some("streamable-http")),
            "ZCode" => (Some("stdio"), Some("http")),
            _ => (Some("stdio"), Some("sse")),
        };
        assert_eq!(local["content"]["transport"].as_str(), kind, "{tool}");
        assert_eq!(remote["content"]["transport"].as_str(), other, "{tool}");
        assert_eq!(local["content"]["command"], "node index.js a b", "{tool}");
        assert_eq!(local["content"]["env"]["entries"][0]["name"], "API_KEY");
        assert!(
            local["content"]["env"]["entries"][0]["secret"].is_number(),
            "{tool}"
        );
        assert!(!local.to_string().contains("fixture-private-key"));
        assert_eq!(local["fields"].as_array().unwrap().len(), 1);
        assert_eq!(local["fields"][0]["name"], "enabled");
        assert_eq!(remote["content"]["url"], "https://example.org/mcp");
        assert!(remote["content"]["headers"]["entries"][0]["secret"].is_number());
        assert!(!remote.to_string().contains("fixture-private-key"));
        assert!(remote.get("fields").is_none());
    }
}

#[test]
fn skill_header_and_provider_have_fields() {
    let f = Fixture::new();
    f.home(
        ".config/opencode/skills/review/SKILL.md",
        "---\nname: review\ndescription: summary\nlicense: MIT\n---\nBody",
    );
    f.home(
        ".kimi-code/config.toml",
        "[providers.fixture]\ntype='openai'\napi_key='fixture-private-key'",
    );
    let c = read(&f, "OpenCode", None);
    let skill = json!(row(&c, "review"));
    assert_eq!(skill["owner"], "skill");
    assert_eq!(skill["fields"][0]["name"], "license");
    let c = read(&f, "Kimi Code", None);
    let provider = json!(row(&c, "providers.fixture"));
    assert_eq!(provider["owner"], "provider");
    assert_eq!(provider["fields"].as_array().unwrap().len(), 2);
    let setting = setting(&c, "providers.fixture");
    assert_eq!((setting.value.shape, setting.value.count), (Shape::Map, 2));
    assert!(setting.value.entries.is_empty());
    assert!(
        row(&c, "providers.fixture")
            .fields
            .iter()
            .any(|f| f.name == "api_key" && f.value.secret.is_some())
    );
    assert!(!provider.to_string().contains("fixture-private-key"));
}

#[test]
fn a_list_item_uses_the_documentation_for_its_list() {
    let f = Fixture::new();
    f.home(
        OC,
        r#"{"skills":{"urls":["https://example.org/skills"]},"theme":"dark"}"#,
    );
    let c = read(&f, "OpenCode", None);
    let skill = setting(&c, "https://example.org/skills");
    assert_eq!(skill.doc_key.as_deref(), Some("skills.urls"));
    assert_eq!(skill.topic.as_deref(), Some("context"));
    assert_eq!(skill.value.text, "https://example.org/skills");
    let old = setting(&c, "theme");
    assert!(old.doc_key.is_none() && !old.documented_below);
}

#[test]
fn policy_keys_use_the_requirements_domain() {
    let f = Fixture::new();
    f.system(
        "Library/Application Support/Kimi/Code/policy.toml",
        "[mcp]\ndenied_servers = ['docs']\n",
    );
    let c = read(&f, "Kimi Code", None);
    let denied = setting(&c, "mcp.denied_servers");
    assert_eq!(denied.domain, ConfigDomain::Requirements);
    assert_eq!(denied.value.entries[0].text, "docs");
}

#[test]
fn settings_are_read_even_without_a_table() {
    let f = Fixture::new();
    f.home(
        AG,
        r#"{"flag":false,"count":5,"tag":"ok","list":[1,2],
            "options":{"token":"fixture-private-key"}}"#,
    );
    let c = read(&f, "Antigravity CLI", None);
    assert_eq!(json!(row(&c, "flag"))["content"]["value"]["text"], "false");
    assert_eq!(json!(row(&c, "count"))["content"]["value"]["text"], "5");
    assert_eq!(json!(row(&c, "tag"))["content"]["value"]["text"], "ok");
    assert_eq!(
        json!(row(&c, "list"))["content"]["value"]["entries"][1]["text"],
        "2"
    );
    let options = setting(&c, "options");
    assert_eq!(options.domain, ConfigDomain::Config);
    assert!(options.doc_key.is_none() && options.topic.is_none() && !options.documented_below);
    let entry = &options.value.entries[0];
    assert_eq!(entry.name.as_deref(), Some("token"));
    assert_eq!(entry.text, "••••••••");
    let written = entry.written.as_ref().unwrap();
    let file = c.files.iter().find(|f| f.id == written.file).unwrap();
    let index = entry.secret.unwrap();
    assert_eq!(
        c.scan
            .reveal_secret(&file.id, index, &file.revision)
            .unwrap(),
        "fixture-private-key"
    );
    assert!(c.scan.reveal_secret(&file.id, index, "outdated").is_err());
    assert!(
        !json!(c.scan.report())
            .to_string()
            .contains("fixture-private-key")
    );
}
