//! Configuration sources preserve the layer of a damaged file and resolve model catalog references
//! relative to the declaring file.

use crate::fixtures::Fixture;
use layerglass_core::model::{Detail, KindId, Shape, ToolId, UseState};
use layerglass_core::{change_matters, scan};

#[test]
fn replacing_a_table_keeps_every_merged_source_link_on_a_real_row() {
    let f = Fixture::new();
    f.home(
        ".codex/config.toml",
        &format!(
            "features = \"invalid scalar\"\n[projects.\"{}\"]\ntrust_level = \"trusted\"\n",
            f.path("work/app").display()
        ),
    );
    f.home("work/app/README.md", "project");
    f.system("etc/codex/config.toml", "[features]\nhooks = false\n");
    let scanned = scan(&f.roots);
    let setup = &scanned
        .report()
        .tools
        .iter()
        .find(|tool| tool.id == ToolId::Codex)
        .expect("Codex")
        .setups[0];
    let project = &setup.projects[0];
    let rows: Vec<_> = setup
        .kinds
        .iter()
        .chain(&project.kinds)
        .filter(|kind| kind.id == KindId::CodexConfig)
        .flat_map(|kind| &kind.items)
        .collect();
    let settings = project.settings.as_ref().expect("settings");
    let feature = settings
        .merged
        .iter()
        .find(|key| key.key == "features")
        .expect("feature");
    assert_eq!(feature.value.as_ref().unwrap().text, "invalid scalar");
    for key in &settings.merged {
        assert!(rows.iter().any(|row| row.id == key.winner));
        for id in &key.all {
            assert!(
                rows.iter().any(|row| row.id == *id),
                "missing row for {}",
                key.key
            );
        }
    }
}

#[test]
fn broken_configuration_keeps_its_layer_while_valid_sources_still_merge() {
    let f = Fixture::new();
    f.home(
        ".codex/config.toml",
        &format!(
            "model = \"user\"\n[projects.\"{}\"]\ntrust_level = \"trusted\"\n",
            f.path("work/app").display()
        ),
    );
    f.home("work/app/.codex/config.toml", "model = [\n");
    f.system("etc/codex/config.toml", "model = \"system\"\n");
    let scan = scan(&f.roots);
    let setup = &scan
        .report()
        .tools
        .iter()
        .find(|tool| tool.id == ToolId::Codex)
        .expect("Codex")
        .setups[0];
    let project = &setup.projects[0];
    let settings = project.settings.as_ref().expect("settings");
    let broken = scan
        .report()
        .files
        .iter()
        .find(|file| file.path.ends_with("work/app/.codex/config.toml"))
        .expect("broken source");
    assert_eq!(settings.layered[0].file, broken.id);
    assert!(!settings.apart.contains(&broken.id));
    assert!(
        project
            .kinds
            .iter()
            .find(|kind| kind.id == KindId::CodexConfig)
            .expect("config")
            .unread
            .contains(&broken.id)
    );
    assert_eq!(
        settings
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
}

#[test]
fn model_catalog_paths_follow_the_declaring_file_in_base_profile_and_project_config() {
    let f = Fixture::new();
    f.home(
        ".codex/config.toml",
        &format!(
            "model_catalog_json = \"base.json\"\n[projects.\"{}\"]\ntrust_level = \"trusted\"\n",
            f.path("work/app").display()
        ),
    );
    f.home(
        ".codex/review.config.toml",
        "model_catalog_json = \"review.json\"\n",
    );
    f.home(".codex/base.json", "{}");
    f.home(".codex/review.json", "{}");
    f.home(
        "work/app/.codex/config.toml",
        "model_catalog_json = \"project.json\"\n",
    );
    f.home("work/app/.codex/project.json", "{}");
    let scan = scan(&f.roots);
    let setup = &scan
        .report()
        .tools
        .iter()
        .find(|tool| tool.id == ToolId::Codex)
        .expect("Codex")
        .setups[0];
    let all = setup
        .kinds
        .iter()
        .chain(&setup.projects[0].kinds)
        .filter(|kind| kind.id == KindId::CodexConfig)
        .flat_map(|kind| &kind.items);
    let mut paths = Vec::new();
    for item in all.filter(|item| item.name == "model_catalog_json") {
        let Detail::ConfigKey(key) = &item.detail else {
            panic!("key")
        };
        assert_eq!(key.uses.len(), 1);
        assert_eq!(key.uses[0].state, UseState::Found);
        let id = key.uses[0].file.as_ref().expect("reference");
        paths.push(
            scan.report()
                .files
                .iter()
                .find(|file| file.id == *id)
                .expect("file")
                .path
                .clone(),
        );
    }
    assert_eq!(paths.len(), 3);
    assert!(paths.iter().any(|path| path.ends_with("/.codex/base.json")));
    assert!(
        paths
            .iter()
            .any(|path| path.ends_with("/.codex/review.json"))
    );
    assert!(
        paths
            .iter()
            .any(|path| path.ends_with("work/app/.codex/project.json"))
    );
    let merged = setup.projects[0]
        .settings
        .as_ref()
        .expect("settings")
        .merged
        .iter()
        .find(|key| key.key == "model_catalog_json")
        .expect("merged");
    assert_eq!(merged.value.as_ref().unwrap().text, "project.json");
}

#[test]
fn a_changed_value_type_replaces_the_old_subtree_and_arrays_replace_whole_lists() {
    let f = Fixture::new();
    f.home(".codex/config.toml", &format!("items = [\"old\", \"kept-by-mistake\"]\n[custom]\nold = true\n[projects.\"{}\"]\ntrust_level = \"trusted\"\n", f.path("work/app").display()));
    f.home(
        "work/app/.codex/config.toml",
        "items = [\"new\"]\ncustom = \"replacement\"\n",
    );
    let scan = scan(&f.roots);
    let setup = &scan
        .report()
        .tools
        .iter()
        .find(|tool| tool.id == ToolId::Codex)
        .expect("Codex")
        .setups[0];
    let settings = setup.projects[0].settings.as_ref().expect("settings");
    let custom = settings
        .merged
        .iter()
        .find(|key| key.key == "custom")
        .expect("custom")
        .value
        .as_ref()
        .unwrap();
    assert_eq!(custom.shape, Shape::String);
    assert_eq!(custom.text, "replacement");
    assert!(custom.entries.is_empty());
    let items = settings
        .merged
        .iter()
        .find(|key| key.key == "items")
        .expect("items")
        .value
        .as_ref()
        .unwrap();
    assert_eq!(items.count, 1);
    assert_eq!(
        items
            .entries
            .iter()
            .map(|entry| entry.text.as_str())
            .collect::<Vec<_>>(),
        ["new"]
    );
}

#[test]
fn new_or_removed_project_markers_refresh_the_configuration_chain() {
    let f = Fixture::new();
    f.home(
        ".codex/config.toml",
        &format!(
            "project_root_markers = [\".anchor\", \"literal*\"]\n[projects.\"{}\"]\ntrust_level = \"trusted\"\n[projects.\"{}\"]\ntrust_level = \"trusted\"\n",
            f.path("work/repo/sub").display(), f.path("work/repo").display()
        ),
    );
    f.home("work/repo/sub/README.md", "project");
    let first = scan(&f.roots);
    assert!(change_matters(
        &first.watch_paths(),
        &f.path("work/repo/.anchor")
    ));
    assert!(change_matters(
        &first.watch_paths(),
        &f.path("work/repo/literal*")
    ));
    assert!(!change_matters(
        &first.watch_paths(),
        &f.path("work/repo/literal-source.swift")
    ));
    f.home("work/repo/.anchor", "");
    f.home("work/repo/.codex/config.toml", "model = \"root\"\n");
    let second = scan(&f.roots);
    assert!(change_matters(
        &second.watch_paths(),
        &f.path("work/repo/.anchor")
    ));
    let setup = &second
        .report()
        .tools
        .iter()
        .find(|tool| tool.id == ToolId::Codex)
        .expect("Codex")
        .setups[0];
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
        "root"
    );
}
