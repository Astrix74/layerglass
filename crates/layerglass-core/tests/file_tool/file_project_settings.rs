use crate::fixtures::Fixture;
use layerglass_core::{
    NoPreferences, PreviewDirectory,
    model::{
        Detail, Item, KindId, MergeHow, MergedKey, ProjectSettings, SettingExclusion, Source,
        ToolId, declaration::State,
    },
    rules::effective_kinds,
    scan_with_preview,
};
use std::sync::Arc;

fn settings(f: &Fixture, tool: &str) -> (ProjectSettings, Vec<Item>) {
    f.home("repo/work/AGENTS.md", "demo");
    let grant = PreviewDirectory::open(&f.path("repo/work"), &f.roots).unwrap();
    let snapshot = scan_with_preview(&f.roots, Arc::new(NoPreferences), Some(&grant), |_| {});
    let id = ToolId::try_from(tool.to_owned()).unwrap();
    let setup = &snapshot
        .report()
        .tools
        .iter()
        .find(|t| t.id == id)
        .unwrap()
        .setups[0];
    let project = &setup.projects[0];
    let settings = project.settings.clone().expect("project settings");
    let items = effective_kinds(setup, project)
        .into_iter()
        .find(|k| k.id == KindId::Settings)
        .unwrap()
        .items;
    for key in &settings.merged {
        assert!(key.all.contains(&key.winner));
        for id in &key.all {
            let row = item(&items, id);
            assert!(settings.layered.iter().any(|layer| layer.file == row.file));
            assert!(!settings.not_counted.iter().any(|row| &row.item == id));
        }
    }
    assert_eq!(settings.merged.len(), settings.count as usize);
    assert!(settings.unresolved.is_empty());
    (settings, items)
}

fn item<'a>(items: &'a [Item], id: &str) -> &'a Item {
    items.iter().find(|row| row.id == id).unwrap()
}

fn key<'a>(settings: &'a ProjectSettings, name: &str) -> &'a MergedKey {
    settings
        .merged
        .iter()
        .find(|key| key.key == name)
        .unwrap_or_else(|| panic!("missing {name}: {:?}", settings.merged))
}

fn combined(key: &MergedKey, items: &[Item], first: Source) {
    assert_eq!(key.how, MergeHow::Combined);
    assert_eq!(key.all.len(), 2);
    assert_eq!(key.winner, key.all[0]);
    assert_eq!(item(items, &key.all[0]).source, first);
    assert_eq!(item(items, &key.all[1]).source, Source::User);
    assert!(key.value.is_none());
}

#[test]
fn opencode_keeps_both_provider_and_list_declarations_without_inventing_a_value() {
    let f = Fixture::new();
    f.home(
        ".config/opencode/opencode.json",
        r#"{"providers":{"demo":{"name":"demo"}},"watcher":{"ignore":["a"]}}"#,
    );
    f.home("repo/work/opencode.json",r#"{"providers":{"demo":{"settings":{"baseURL":"https://example.org"}}},"watcher":{"ignore":["a","b"]}}"#);
    let (settings, items) = settings(&f, "openCode");
    assert_eq!(settings.count, 2);
    combined(key(&settings, "watcher.ignore"), &items, Source::Project);
    let provider = settings
        .merged
        .iter()
        .find(|row| row.key.ends_with("demo"))
        .unwrap();
    combined(provider, &items, Source::Project);
}

#[test]
fn opencode_preserves_file_priority_and_key_order_and_sets_terminal_files_apart() {
    let f = Fixture::new();
    f.home(
        ".config/opencode/opencode.json",
        r#"{"timezone":"UTC","model":"demo/user"}"#,
    );
    f.home(".config/opencode/cli.json", r#"{"animations":true}"#);
    f.home(
        "repo/work/opencode.json",
        r#"{"shell":"zsh","model":"demo/project"}"#,
    );
    let (settings, items) = settings(&f, "openCode");
    assert_eq!(
        settings
            .merged
            .iter()
            .map(|k| k.key.as_str())
            .collect::<Vec<_>>(),
        ["shell", "model", "timezone"]
    );
    let model = key(&settings, "model");
    assert_eq!(model.how, MergeHow::Wins);
    assert_eq!(model.all.len(), 2);
    assert_eq!(model.winner, model.all[0]);
    assert_eq!(model.value.as_ref().unwrap().text, "demo/project");
    assert_eq!(settings.layered.len(), 2);
    for (layer, id) in settings.layered.iter().zip(&model.all) {
        assert_eq!(layer.file, item(&items, id).file);
    }
    assert_eq!(settings.layered[0].source, Source::Project);
    assert_eq!(settings.layered[1].source, Source::User);
    assert_eq!(
        settings.apart,
        [items
            .iter()
            .find(|i| i.name == "animations")
            .unwrap()
            .file
            .clone()]
    );
    assert!(settings.not_counted.is_empty());
}

#[test]
fn an_overridden_alias_without_a_selected_namesake_is_not_counted() {
    let f = Fixture::new();
    f.home(
        ".config/opencode/opencode.json",
        r#"{"snapshot":false,"snapshots":true,"shell":42,"unknown":1,"theme":"demo"}"#,
    );
    let (settings, items) = settings(&f, "openCode");
    assert_eq!(settings.count, 1);
    assert_eq!(settings.merged[0].key, "snapshots");
    assert_eq!(settings.not_counted.len(), 4);
    for (name, state) in [
        ("snapshot", State::Overridden),
        ("shell", State::Invalid),
        ("unknown", State::Declared),
        ("theme", State::Disabled),
    ] {
        let row = items.iter().find(|i| i.name == name).unwrap();
        let Detail::Declaration(d) = &row.detail else {
            panic!()
        };
        assert_eq!(d.state, state, "{name}");
        let excluded = settings
            .not_counted
            .iter()
            .find(|x| x.item == row.id)
            .unwrap();
        assert_eq!(
            excluded.reason,
            SettingExclusion::Rule {
                state,
                reason: d.reason
            }
        );
    }
}

#[test]
fn unread_files_and_the_settings_they_affect_keep_their_own_reasons() {
    let f = Fixture::new();
    f.home(".config/opencode/opencode.json", r#"{"model":"demo/user"}"#);
    let outside = f.home("outside.json", "{}");
    f.link(&outside, "repo/work/opencode.json");
    let (settings, items) = settings(&f, "openCode");
    assert!(settings.merged.is_empty());
    assert!(settings.layered.is_empty());
    assert_eq!(settings.not_counted.len(), 2);
    for excluded in &settings.not_counted {
        let Detail::Declaration(d) = &item(&items, &excluded.item).detail else {
            panic!()
        };
        assert_eq!(d.state, State::Unconfirmed);
        assert_eq!(
            excluded.reason,
            SettingExclusion::Rule {
                state: d.state,
                reason: d.reason
            }
        );
    }
}

#[test]
fn kimi_lists_managed_rules_before_user_rules_and_keeps_requirements_apart() {
    let f = Fixture::new();
    f.home(
        ".kimi-code/config.toml",
        "permission.rules = [{decision='deny',pattern='Read'}]",
    );
    f.system(
        "Library/Application Support/Kimi/Code/config.toml",
        "permission.rules = [{decision='deny',pattern='Write'}]",
    );
    f.system(
        "Library/Application Support/Kimi/Code/policy.toml",
        "plugins.denied_plugins=['demo']",
    );
    let (settings, items) = settings(&f, "kimiCode");
    combined(key(&settings, "permission.rules"), &items, Source::Managed);
    assert_eq!(settings.apart.len(), 1);
    assert!(
        settings
            .not_counted
            .iter()
            .all(|row| item(&items, &row.item).file != settings.apart[0])
    );
}

#[test]
fn zcode_keeps_both_hook_switches_and_uses_the_nearer_project_timeout() {
    let f = Fixture::new();
    f.home(".zcode/cli/config.json", r#"{"hooks":{"enabled":true}}"#);
    f.home("repo/.git/HEAD", "ref: refs/heads/main");
    f.home("repo/.zcode/config.json", r#"{"hooks":{"timeoutMs":200}}"#);
    f.home(
        "repo/work/.zcode/config.json",
        r#"{"hooks":{"enabled":false,"timeoutMs":100}}"#,
    );
    let (settings, items) = settings(&f, "zCode");
    combined(key(&settings, "hooks.enabled"), &items, Source::Project);
    let timeout = key(&settings, "hooks.timeoutMs");
    assert_eq!(timeout.all.len(), 2);
    assert_eq!(timeout.winner, timeout.all[0]);
    assert_eq!(timeout.value.as_ref().unwrap().text, "100");
}

#[test]
fn antigravity_keeps_personal_settings_and_separates_keyboard_shortcuts() {
    let f = Fixture::new();
    f.home(
        ".gemini/antigravity-cli/settings.json",
        r#"{"verbosity":"low"}"#,
    );
    f.home(".gemini/antigravity-cli/keybindings.json", "{}");
    let (settings, items) = settings(&f, "antigravityCli");
    let row = key(&settings, "verbosity");
    assert_eq!(item(&items, &row.winner).source, Source::User);
    assert_eq!(settings.apart.len(), 1);
    assert!(settings.not_counted.is_empty());
}
