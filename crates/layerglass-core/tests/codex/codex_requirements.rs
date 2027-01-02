//! Checks Codex managed configuration, requirement descriptions, and MCP constraints through a
//! normal scan. An in-memory provider supplies system preferences.

use crate::fixtures::Fixture;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use layerglass_core::model::{
    ConfigDomain, ConfigIgnored, Detail, FileOrigin, HookOff, KindId, McpOff, Setup, ToolId,
};
use layerglass_core::{
    PreferenceKey, PreferenceValue, Preferences, Scan, scan, scan_with_preferences,
    setting_sentence,
};
use std::sync::Arc;

struct TestPreferences {
    config: Option<PreferenceValue>,
    requirements: Option<PreferenceValue>,
}

impl Preferences for TestPreferences {
    fn read(&self, key: PreferenceKey) -> Option<PreferenceValue> {
        let found = match key {
            PreferenceKey::CodexConfig => &self.config,
            PreferenceKey::CodexRequirements => &self.requirements,
        };
        found.as_ref().map(|value| PreferenceValue {
            value: value.value.clone(),
            forced: value.forced,
        })
    }
}

fn value(text: &str, forced: bool) -> PreferenceValue {
    PreferenceValue {
        value: Some(STANDARD.encode(text)),
        forced,
    }
}

fn setup(scan: &Scan) -> &Setup {
    &scan
        .report()
        .tools
        .iter()
        .find(|tool| tool.id == ToolId::Codex)
        .expect("Codex")
        .setups[0]
}

#[test]
fn forced_preferences_override_legacy_project_and_user_values_with_their_real_source() {
    let f = Fixture::new();
    f.home(
        ".codex/config.toml",
        &format!(
            "model = \"user\"\n[projects.\"{}\"]\ntrust_level = \"trusted\"\n",
            f.path("work/app").display()
        ),
    );
    f.system("etc/codex/config.toml", "model = \"system\"\n");
    f.system(
        "etc/codex/managed_config.toml",
        "model = \"legacy\"\n[mcp_servers.docs]\ncommand = \"managed-server\"\n",
    );
    f.home(
        "work/app/.codex/config.toml",
        "model = \"project\"\n[mcp_servers.docs.env]\nLOCAL = \"project-value\"\n",
    );
    f.home(
        ".codex/hooks.json",
        r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"check"}]}]}}"#,
    );
    let prefs = Arc::new(TestPreferences {
        config: Some(value(
            "model = \"mdm\"\n[mcp_servers.docs.env]\nAPI_KEY = \"mdm-secret\"\n",
            true,
        )),
        requirements: Some(value("[features]\nhooks = false\n", true)),
    });
    let scan = scan_with_preferences(&f.roots, prefs);
    let project = &setup(&scan).projects[0];
    let settings = project.settings.as_ref().expect("settings");
    let model = settings
        .merged
        .iter()
        .find(|key| key.key == "model")
        .expect("model");
    assert_eq!(model.value.as_ref().unwrap().text, "mdm");
    let meta = scan
        .report()
        .files
        .iter()
        .find(|file| {
            file.id
                == model
                    .value
                    .as_ref()
                    .unwrap()
                    .written
                    .as_ref()
                    .expect("source")
                    .file
        })
        .expect("preference");
    assert!(
        matches!(&meta.origin, FileOrigin::Preference { domain, key, forced: true } if domain == "com.openai.codex" && key == "config_toml_base64")
    );
    assert!(!meta.path.ends_with(".toml"));
    let mcp = settings
        .merged
        .iter()
        .find(|key| key.key == "mcp_servers")
        .expect("MCP");
    let api_key = mcp
        .value
        .as_ref()
        .unwrap()
        .entries
        .iter()
        .find(|entry| entry.name.as_deref() == Some("API_KEY"))
        .expect("key");
    assert_eq!(api_key.text, "••••••••");
    assert_eq!(
        scan.reveal_secret(
            &api_key.written.as_ref().expect("source").file,
            api_key.secret.expect("secret"),
            &meta.revision
        )
        .expect("reveal"),
        "mdm-secret"
    );
    assert!(
        mcp.value
            .as_ref()
            .unwrap()
            .entries
            .iter()
            .any(|entry| entry.name.as_deref() == Some("LOCAL"))
    );
    let kinds = layerglass_core::rules::effective_kinds(setup(&scan), project);
    assert!(kinds.iter().find(|kind| kind.id == KindId::CodexHooks).expect("hooks").items.iter().all(|item| matches!(&item.detail, Detail::Hook(hook) if hook.off == Some(HookOff::FeatureOff))));
}

#[test]
fn ordinary_preferences_remain_visible_without_becoming_managed_configuration() {
    let f = Fixture::new();
    f.home(
        ".codex/config.toml",
        &format!(
            "model = \"user\"\n[projects.\"{}\"]\ntrust_level = \"trusted\"\n",
            f.path("work/app").display()
        ),
    );
    f.home("work/app/README.md", "project");
    let prefs = Arc::new(TestPreferences {
        config: Some(value("model = \"ordinary-pref\"\n", false)),
        requirements: None,
    });
    let scan = scan_with_preferences(&f.roots, prefs);
    let setup = setup(&scan);
    assert_eq!(
        setup.projects[0]
            .settings
            .as_ref()
            .expect("settings")
            .merged
            .iter()
            .find(|key| key.key == "model")
            .expect("model")
            .value
            .as_ref()
            .unwrap()
            .text,
        "user"
    );
    let preference = scan
        .report()
        .files
        .iter()
        .find(|file| matches!(file.origin, FileOrigin::Preference { forced: false, .. }))
        .expect("preference");
    assert!(
        setup
            .files
            .iter()
            .find(|file| file.file == preference.id)
            .expect("file")
            .idle
    );
    let item = setup
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::CodexConfig)
        .expect("config")
        .items
        .iter()
        .find(|item| item.file == preference.id)
        .expect("row");
    assert!(
        matches!(&item.detail, Detail::ConfigKey(key) if key.ignored == Some(ConfigIgnored::UnmanagedPreference))
    );
}

#[test]
fn requirements_have_their_own_catalog_and_match_mcp_identities_before_masking() {
    let f = Fixture::new();
    f.home(
        ".codex/config.toml",
        r#"
[mcp_servers.command]
command = "node"
args = ["server.js", "--token=private"]
[mcp_servers.remote]
url = "https://example.com/mcp"
[mcp_servers.blocked]
command = "node"
args = ["else.js"]
"#,
    );
    f.system(
        "etc/codex/requirements.toml",
        r#"
allowed_approval_policies = ["on-request"]
[mcp_servers.command.identity.command]
executable = "node"
args = [{ match = "exact", value = "server.js" }, { match = "prefix", value = "--token=" }]
[mcp_servers.remote.identity.url]
match = "regex"
expression = "https://example[.]com/mcp"
"#,
    );
    let scan = scan(&f.roots);
    let setup = setup(&scan);
    let mcp = setup
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::CodexMcp)
        .expect("MCP");
    let off = |name: &str| match &mcp
        .items
        .iter()
        .find(|item| item.name == name)
        .expect("server")
        .detail
    {
        Detail::McpServer(server) => server.off,
        _ => panic!("MCP detail"),
    };
    assert_eq!(off("command"), None);
    assert_eq!(off("remote"), None);
    assert_eq!(off("blocked"), Some(McpOff::Requirement));
    let config = setup
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::CodexConfig)
        .expect("config");
    let item = config
        .items
        .iter()
        .find(|item| item.name == "allowed_approval_policies")
        .expect("requirement row");
    let Detail::ConfigKey(key) = &item.detail else {
        panic!("config key");
    };
    assert_eq!(key.domain, ConfigDomain::Requirements);
    assert!(
        setting_sentence(
            ToolId::Codex,
            key.domain,
            key.doc_key.as_deref().expect("documented")
        )
        .is_some()
    );
    assert!(
        layerglass_core::item_docs(ToolId::Codex, item, KindId::CodexConfig)
            .expect("docs")
            .en
            .ends_with("#requirementstoml")
    );
    assert!(
        scan.read_file(&item.file)
            .expect("file")
            .marks
            .iter()
            .any(|mark| mark.key.as_deref() == Some("allowed_approval_policies"))
    );
}

#[test]
fn configuration_switches_preserve_an_invalid_hook_type() {
    let f = Fixture::new();
    f.home(".codex/config.toml", "[features]\nhooks = false\n");
    f.home(
        ".codex/hooks.json",
        r#"{"hooks":{"Stop":[{"hooks":[{"type":"future","command":"/missing.sh"}]}]}}"#,
    );
    let scan = scan(&f.roots);
    let items = &setup(&scan)
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::CodexHooks)
        .expect("hooks")
        .items;
    assert_eq!(items.len(), 1);
    let Detail::Hook(hook) = &items[0].detail else {
        panic!("hook")
    };
    assert_eq!(hook.off, Some(HookOff::InvalidType));
    assert!(hook.runs.is_empty());
    assert!(hook.uses.is_empty());
}
