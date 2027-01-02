//! A normal scan applies values enforced by the administrator to providers, configuration merging,
//! and file references. Sources still point to the original requirements.

use crate::fixtures::Fixture;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use layerglass_core::model::{Detail, KindId, Provider, Setup, ToolId, UseHow};
use layerglass_core::{
    PreferenceKey, PreferenceValue, Preferences, Scan, scan, scan_with_preferences,
};
use std::sync::Arc;

fn setup(scanned: &Scan) -> &Setup {
    &scanned
        .report()
        .tools
        .iter()
        .find(|tool| tool.id == ToolId::Codex)
        .expect("Codex")
        .setups[0]
}

fn record(f: &Fixture, extra: &str) {
    f.home(
        ".codex/config.toml",
        &format!(
            "{extra}\n[projects.\"{}\"]\ntrust_level=\"trusted\"\n",
            f.path("work/app").display()
        ),
    );
    f.home("work/app/README.md", "project");
}

struct RequiredPreference(String);

impl Preferences for RequiredPreference {
    fn read(&self, key: PreferenceKey) -> Option<PreferenceValue> {
        (key == PreferenceKey::CodexRequirements).then(|| PreferenceValue {
            value: Some(STANDARD.encode(&self.0)),
            forced: true,
        })
    }
}

#[test]
fn exact_requirements_choose_the_provider_and_replace_its_complete_definition() {
    let f = Fixture::new();
    record(
        &f,
        r#"
model_provider = "user"
[model_providers.user]
base_url = "https://user.example/api"
[model_providers.corp]
base_url = "https://local.example/api"
env_key = "LOCAL_PROVIDER_TOKEN"
[model_providers.corp.http_headers]
legacy = "local-only"
"#,
    );
    f.system("etc/codex/requirements.toml", "model_provider=\"corp\"\n[model_providers.corp]\nname=\"Managed\"\nbase_url=\"https://system.example/api\"\n");
    let scanned = scan_with_preferences(
        &f.roots,
        Arc::new(RequiredPreference(
            "[model_providers.corp]\nbase_url=\"https://required.example/api\"\n".to_owned(),
        )),
    );
    assert!(
        matches!(&setup(&scanned).provider, Some(Provider::Endpoint { host }) if host == "required.example")
    );
    let settings = setup(&scanned).projects[0]
        .settings
        .as_ref()
        .expect("settings");
    let provider = settings
        .merged
        .iter()
        .find(|row| row.key == "model_provider")
        .expect("provider");
    assert_eq!(provider.value.as_ref().unwrap().text, "corp");
    let providers = settings
        .merged
        .iter()
        .find(|row| row.key == "model_providers")
        .expect("providers");
    assert!(
        providers
            .value
            .as_ref()
            .unwrap()
            .entries
            .iter()
            .any(|entry| entry.name.as_deref() == Some("user"))
    );
    assert!(
        providers
            .value
            .as_ref()
            .unwrap()
            .entries
            .iter()
            .any(|entry| entry.text == "Managed")
    );
    assert!(
        !providers
            .value
            .as_ref()
            .unwrap()
            .entries
            .iter()
            .any(|entry| entry.name.as_deref() == Some("env_key"))
    );
    assert!(
        !providers
            .value
            .as_ref()
            .unwrap()
            .entries
            .iter()
            .any(|entry| entry.name.as_deref() == Some("legacy"))
    );
    let config = setup(&scanned)
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::CodexConfig)
        .expect("config");
    for row in &settings.merged {
        assert!(
            config.items.iter().any(|item| item.id == row.winner),
            "missing winner for {}",
            row.key
        );
        assert!(
            row.all
                .iter()
                .all(|id| config.items.iter().any(|item| item.id == *id))
        );
        assert!(row.all.contains(&row.winner));
    }
}

#[test]
fn a_required_model_catalog_keeps_its_reference_and_source() {
    let f = Fixture::new();
    record(&f, "model_catalog_json=\"local.json\"\n");
    f.home(".codex/local.json", "{}");
    let target = f.home("catalog/required.json", "{}");
    f.system(
        "etc/codex/requirements.toml",
        &format!("model_catalog_json=\"{}\"\n", target.display()),
    );
    let scanned = scan(&f.roots);
    let target = scanned
        .report()
        .files
        .iter()
        .find(|file| file.path.ends_with("catalog/required.json"))
        .expect("required catalog");
    let config = setup(&scanned)
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::CodexConfig)
        .expect("config");
    let item = config.items.iter().find(|item| item.name == "model_catalog_json" && matches!(&item.detail, Detail::ConfigKey(key) if key.domain == layerglass_core::model::ConfigDomain::Requirements)).expect("requirement");
    let Detail::ConfigKey(key) = &item.detail else {
        panic!("key")
    };
    assert!(
        key.uses
            .iter()
            .any(|use_| use_.how == UseHow::Select && use_.file.as_deref() == Some(&target.id))
    );
    let settings = setup(&scanned).projects[0]
        .settings
        .as_ref()
        .expect("settings");
    let merged = settings
        .merged
        .iter()
        .find(|row| row.key == "model_catalog_json")
        .expect("catalog");
    assert_eq!(merged.winner, item.id);
    assert_eq!(
        merged
            .value
            .as_ref()
            .unwrap()
            .written
            .as_ref()
            .expect("source")
            .file,
        item.file
    );
}

#[test]
fn required_memory_features_use_the_same_value_and_source_as_the_project_page() {
    for table in ["features", "feature_requirements"] {
        let f = Fixture::new();
        record(&f, "[features]\nmemories=true\n");
        f.home(".codex/memories/MEMORY.md", "memory");
        f.system(
            "etc/codex/requirements.toml",
            &format!("[{table}]\nmemories=false\n"),
        );
        let scanned = scan(&f.roots);
        let current = setup(&scanned);
        let merged = current.projects[0]
            .settings
            .as_ref()
            .expect("settings")
            .merged
            .iter()
            .find(|row| row.key == "features.memories")
            .expect("effective feature");
        assert_eq!(merged.value.as_ref().unwrap().text, "false");
        let item = &current
            .kinds
            .iter()
            .find(|kind| kind.id == KindId::CodexMemories)
            .expect("memories")
            .items[0];
        let Detail::Memories(memories) = &item.detail else {
            panic!("memory")
        };
        let switch = memories
            .switches
            .iter()
            .find(|use_| use_.text == "features.memories = false")
            .expect("required switch");
        assert_eq!(switch.item.as_ref(), Some(&merged.winner));
        let config = current
            .kinds
            .iter()
            .find(|kind| kind.id == KindId::CodexConfig)
            .expect("config");
        assert!(config.items.iter().any(|item| item.id == merged.winner));
    }
}

#[test]
fn exact_settings_replace_exporters_but_keep_unmanaged_metadata() {
    let f = Fixture::new();
    record(
        &f,
        "check_for_update_on_startup=true\n[feedback]\nenabled=true\n[otel.exporter.otlp-http]\nendpoint=\"https://local.example\"\nheaders={local=\"header\"}\n[otel.span_attributes]\nlocal=\"keep\"\nshared=\"local\"\n",
    );
    f.system("etc/codex/requirements.toml", "check_for_update_on_startup=false\n[feedback]\nenabled=false\n[otel.exporter.otlp-http]\nendpoint=\"https://required.example\"\n[otel.span_attributes]\nshared=\"required\"\n");
    let scanned = scan(&f.roots);
    let settings = setup(&scanned).projects[0]
        .settings
        .as_ref()
        .expect("settings");
    for name in ["check_for_update_on_startup", "feedback.enabled"] {
        assert_eq!(
            settings
                .merged
                .iter()
                .find(|row| row.key == name)
                .expect("required value")
                .value
                .as_ref()
                .unwrap()
                .text,
            "false"
        );
    }
    assert!(
        !settings
            .merged
            .iter()
            .any(|row| row.key.contains("headers"))
    );
    assert!(
        settings
            .merged
            .iter()
            .any(|row| row.value.as_ref().unwrap().text == "https://required.example")
    );
    let attributes = settings
        .merged
        .iter()
        .find(|row| row.key == "otel.span_attributes")
        .expect("attributes");
    assert!(
        attributes
            .value
            .as_ref()
            .unwrap()
            .entries
            .iter()
            .any(|entry| entry.name.as_deref() == Some("local") && entry.text == "keep")
    );
    assert!(
        attributes
            .value
            .as_ref()
            .unwrap()
            .entries
            .iter()
            .any(|entry| entry.name.as_deref() == Some("shared") && entry.text == "required")
    );
}
