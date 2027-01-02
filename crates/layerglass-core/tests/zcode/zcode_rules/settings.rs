use super::*;

const INVALID: (&str, &str, Option<&str>) = ("Invalid", "Invalid declaration", None);
const SIBLING: (&str, &str, Option<&str>) = ("Disabled", "Invalid sibling", None);
const UNUSED: (&str, &str, Option<&str>) = ("Disabled", "Not read", None);
const RUNTIME: (&str, &str, Option<&str>) = ("Unconfirmed", "Runtime required", None);

#[test]
fn every_invalid_setting_and_its_siblings_are_visible() {
    let f = Fixture::new();
    f.home(
        ".zcode/cli/config.json",
        r#"{
        "features":{"skill":true,"memory":1},
        "permission":{"allowedTools":["A",false],"mode":"build"},
        "plugins":{"enabled":false,"dirs":["./plug"],"options":{"test":{"k":[]}}},
        "skills":{"roots":["./one",0,"./two"]},
        "hooks":{"enabled":true,"events":{"Stop":[{"hooks":[{"type":"command","command":"a"}]}]}},
        "storage":{"dir":"./other"},
        "madeUp":false
    }"#,
    );
    let c = personal(&f);
    for key in [
        "features.memory",
        "permission.allowedTools",
        "plugins.options.test",
        "skills.roots",
    ] {
        assert_eq!(result(&c, CONFIG, key), INVALID, "{key}");
    }
    for key in [
        "features.skill",
        "permission.mode",
        "plugins.enabled",
        "./plug",
        "./one",
        "./two",
        "hooks.enabled",
        "Stop",
        "storage.dir",
        "madeUp",
    ] {
        assert_eq!(result(&c, CONFIG, key), SIBLING, "{key}");
    }
}

#[test]
fn unknown_keys_are_shown_without_interpreting_nested_values() {
    let f = Fixture::new();
    f.home(".zcode/cli/config.json",r#"{"$schema":"ignored","madeUp":{"x":3},"features":{"memroy":true},"mcp":{"extra":1},"plugins":{"enabled":true},"skills":{"enabled":true},"hooks":{"enabled":true}}"#);
    let c = personal(&f);
    for key in ["madeUp", "features.memroy", "mcp.extra"] {
        assert_eq!(
            result(&c, CONFIG, key),
            ("Declared", "Loading not checked", None)
        );
    }
    for key in ["skills.enabled", "plugins.enabled", "hooks.enabled"] {
        assert_eq!(fact(&c, CONFIG, key).category.key(), "Settings");
    }
    assert_eq!(c.items.len(), 6);
}

#[test]
fn legacy_import_depends_on_file_presence_even_if_the_new_file_is_invalid() {
    let f = Fixture::new();
    let old =
        r#"{"model":{"main":"team/m","lite":"team/n"},"provider":{"team":{"kind":"openai"}}}"#;
    f.home(".zcode/cli/config.json", old);
    f.home("repo/.zcode/config.json", old);
    let c = project(&f);
    for key in ["model.main", "provider.team"] {
        assert_eq!(result(&c, CONFIG, key), RUNTIME);
        assert_eq!(result(&c, PROJECT, key), UNUSED);
    }
    assert_eq!(result(&c, CONFIG, "model.lite"), UNUSED);
    for text in [
        "{",
        r#"{"schemaVersion":1,"config":{"providerConfigRules":{"providerRules":[]},"modelConfigRules":{"providerModelRules":[],"manualProviderModelRules":[]}}}"#,
    ] {
        f.home(".zcode/v2/provider_config.json", text);
        let c = personal(&f);
        for key in ["model.main", "provider.team"] {
            assert_eq!(result(&c, CONFIG, key), UNUSED);
        }
    }
}

#[test]
fn settings_without_a_runtime_consumer_and_closed_memory_are_inactive() {
    let f = Fixture::new();
    f.home(".zcode/cli/config.json",r#"{"features":{"compact":false,"rewind":false,"memory":false},"logging":{"format":"text","level":"warn"},"skills":{"includeInstructions":false},"permission":{"allowMediumRiskInAuto":true},"memory":{"use":true}}"#);
    let c = personal(&f);
    for key in [
        "features.compact",
        "features.rewind",
        "logging.format",
        "logging.level",
        "skills.includeInstructions",
        "permission.allowMediumRiskInAuto",
    ] {
        assert_eq!(result(&c, CONFIG, key), UNUSED, "{key}");
    }
    assert_eq!(
        result(&c, CONFIG, "memory.use"),
        ("Disabled", "Switched off", Some(CONFIG))
    );
    f.home(
        ".zcode/cli/config.json",
        r#"{"features":{"memory":true},"memory":{"use":true}}"#,
    );
    assert_eq!(result(&personal(&f), CONFIG, "memory.use"), HERE);
}

#[test]
fn project_filters_directories_and_personal_settings_before_validation() {
    let f = Fixture::new();
    f.home(
        "repo/.zcode/config.json",
        r#"{
        "features":{"memory":42},
        "skills":{"enabled":0,"roots":["./one","./two"]},
        "plugins":{"dirs":["./kit",3," "],"options":{"abc":1},"enabledPlugins":{"other":true}}
    }"#,
    );
    let c = project(&f);
    for key in [
        "features.memory",
        "skills.enabled",
        "./one",
        "./two",
        "plugins.options.abc",
    ] {
        assert_eq!(result(&c, PROJECT, key), UNUSED, "{key}");
    }
    assert_eq!(
        result(&c, PROJECT, "./kit"),
        ("Unconfirmed", "Trust required", None)
    );
    assert_eq!(result(&c, PROJECT, "plugins.dirs"), INVALID);
    assert_eq!(result(&c, PROJECT, "plugins.enabledPlugins.other"), HERE);
}

#[test]
fn named_switches_and_hook_limits_override_only_the_corresponding_key() {
    let f = Fixture::new();
    f.home(
        ".zcode/cli/config.json",
        r#"{
        "plugins":{"enabledPlugins":{"one":false,"two":false}},
        "command":{"/ship":{"enable":false}},
        "skill":{"/read":{"enable":false}},
        "skills":{"/read":{"enable":true}},
        "hooks":{"timeoutMs":110,"maxOutputBytes":100}
    }"#,
    );
    f.home("repo/.zcode/config.json",r#"{"plugins":{"enabledPlugins":{"one":true}},"command":{"/ship":{}},"hooks":{"timeoutMs":120}}"#);
    let c = project(&f);
    for key in [
        "command./ship",
        "plugins.enabledPlugins.one",
        "hooks.timeoutMs",
    ] {
        assert_eq!(
            result(&c, CONFIG, key),
            ("Overridden", "Higher priority", Some(PROJECT)),
            "{key}"
        );
        assert_eq!(
            result(&c, PROJECT, key),
            ("Selected", "Higher priority", Some(CONFIG)),
            "{key}"
        );
    }
    assert_eq!(
        result(&c, CONFIG, "skill./read"),
        ("Overridden", "Higher priority", Some(CONFIG))
    );
    assert_eq!(
        result(&c, CONFIG, "skills./read"),
        ("Selected", "Higher priority", Some(CONFIG))
    );
    assert_eq!(result(&c, CONFIG, "plugins.enabledPlugins.two"), HERE);
    assert_eq!(result(&c, CONFIG, "hooks.maxOutputBytes"), HERE);
}

#[test]
#[allow(clippy::disallowed_methods)]
fn only_overridable_keys_depend_on_an_unreadable_project() {
    let f = Fixture::new();
    f.home(".zcode/cli/config.json",r#"{"plugins":{"enabledPlugins":{"one":true}},"features":{"memory":true},"hooks":{"timeoutMs":3}}"#);
    let file = f.home("repo/.zcode/config.json", "{}");
    std::fs::hard_link(file, f.path("second")).unwrap();
    let c = project(&f);
    for key in ["hooks.timeoutMs", "plugins.enabledPlugins.one"] {
        assert_eq!(
            result(&c, CONFIG, key),
            ("Unconfirmed", "Incomplete source", Some(PROJECT))
        );
    }
    assert_eq!(result(&c, CONFIG, "features.memory"), HERE);
}

#[test]
fn provider_rules_and_the_default_model_share_file_validation() {
    let f = Fixture::new();
    let path = "~/.zcode/v2/provider_config.json";
    let key = "config.defaultModelSelection";
    for (model, expected, other) in [
        (r#"{"providerId":"team","modelId":"new"}"#, HERE, HERE),
        (r#"{"providerId":"team","modelId":" "}"#, INVALID, SIBLING),
        ("null", INVALID, SIBLING),
    ] {
        let data = format!(
            r#"{{"schemaVersion":1,"config":{{
            "providerConfigRules":{{"providerRules":[{{"providerId":"team","config":{{"group":"standard-personal"}}}}]}},
            "modelConfigRules":{{"providerModelRules":[],"manualProviderModelRules":[]}},
            "defaultModelSelection":{model}
        }}}}"#
        );
        f.home(".zcode/v2/provider_config.json", &data);
        let c = personal(&f);
        assert_eq!(result(&c, path, key), expected);
        assert_eq!(result(&c, path, "team"), other);
    }
}

/// A manual rule configuration with every field filled in.
fn manual_model() -> serde_json::Value {
    serde_json::json!({
        "properties":{
            "contextWindow":128000,"supportsJsonSchemaOutput":true,"supportsNativeWebSearch":false,
            "supportsMidConversationSystem":true,
            "inputFormat":{"supportsImage":true,"supportsVideo":false,"supportsPdf":false}
        },
        "optionSpecs":{
            "reasoningLevel":{"values":["low","high"],"map":"reasoningLevel"},
            "maxOutputTokens":{"max":8192}
        }
    })
}

/// Writes a personal model file using two sets of rules and reads the results for providers and
/// error locations.
fn model_rules(smart: &serde_json::Value, manual: &serde_json::Value) -> (String, Vec<String>) {
    let f = Fixture::new();
    let data = serde_json::json!({"schemaVersion":1,"config":{
        "providerConfigRules":{"providerRules":[{"providerId":"team","config":{}}]},
        "modelConfigRules":{"providerModelRules":smart,"manualProviderModelRules":manual}
    }});
    f.home(".zcode/v2/provider_config.json", &data.to_string());
    let c = personal(&f);
    let path = "~/.zcode/v2/provider_config.json";
    let file = c.files.iter().find(|file| file.path == path).unwrap();
    let wrong = c
        .entries(file)
        .filter(|item| declaration(item).state == State::Invalid)
        .map(|item| item.name.clone())
        .collect();
    (fact(&c, path, "team").state.key().to_owned(), wrong)
}

#[test]
fn model_rules_accept_every_form_zcode_reads() {
    let rule = |config: &serde_json::Value| serde_json::json!([{"providerId":"team","modelId":"m","config":config}]);
    let none = serde_json::json!([]);
    let sparse = serde_json::json!({
        "enabled":null,
        "properties":{"contextWindow":200000,"inputFormat":{"supportsAudio":null},"outputFormat":null},
        "optionSpecs":{"reasoningLevel":{"values":["low"]},"maxOutputTokens":null}
    });
    let mut earlier = manual_model();
    earlier["properties"]["requiresMfjsToolSchema"] = true.into();
    let mut complete = earlier.clone();
    complete["enabled"] = true.into();
    complete["properties"]["supportsToolCall"] = true.into();
    complete["properties"]["outputFormat"] = serde_json::json!({"supportsText":true});
    complete["properties"]["inputFormat"]["supportsText"] = true.into();
    complete["properties"]["inputFormat"]["supportsAudio"] = false.into();
    complete["optionSpecs"]["maxOutputTokens"]["map"] = "maxOutputTokens".into();
    for (smart, manual) in [
        (rule(&serde_json::json!({})), none.clone()),
        (rule(&sparse), none.clone()),
        (none.clone(), rule(&manual_model())),
        (none.clone(), rule(&earlier)),
        (none.clone(), rule(&complete)),
    ] {
        assert_eq!(
            model_rules(&smart, &manual),
            ("Selected".to_owned(), vec![]),
            "{smart} {manual}"
        );
    }
}

#[test]
fn a_wrong_model_rule_rejects_the_file_and_is_located() {
    let rule = |config: &serde_json::Value| serde_json::json!([{"providerId":"team","modelId":"m","config":config}]);
    let none = serde_json::json!([]);
    let changed = |pointer: &str, value: serde_json::Value| {
        let mut model = manual_model();
        *model.pointer_mut(pointer).unwrap() = value;
        rule(&model)
    };
    let mut extra = manual_model();
    extra["properties"]["supportsToolCall"] = true.into();
    for (smart, manual, at) in [
        (
            rule(&serde_json::json!({"contextWindow":1})),
            none.clone(),
            "providerModelRules.0.config.contextWindow",
        ),
        (
            rule(&serde_json::json!({"properties":{"contextWindow":0}})),
            none.clone(),
            "providerModelRules.0.config.properties.contextWindow",
        ),
        (
            rule(&serde_json::json!({"optionSpecs":{"reasoningLevel":{"values":["low","low"]}}})),
            none.clone(),
            "providerModelRules.0.config.optionSpecs.reasoningLevel.values",
        ),
        (
            none.clone(),
            rule(&serde_json::json!({})),
            "manualProviderModelRules.0.config",
        ),
        (
            none.clone(),
            rule(&extra),
            "manualProviderModelRules.0.config.properties.supportsToolCall",
        ),
        (
            none.clone(),
            changed("/properties/inputFormat/supportsPdf", "yes".into()),
            "manualProviderModelRules.0.config.properties.inputFormat.supportsPdf",
        ),
        (
            none.clone(),
            changed(
                "/optionSpecs/reasoningLevel/values",
                serde_json::json!([" "]),
            ),
            "manualProviderModelRules.0.config.optionSpecs.reasoningLevel.values",
        ),
        (
            rule(&serde_json::json!({})),
            rule(&manual_model()),
            "manualProviderModelRules.0",
        ),
    ] {
        let expected = vec![format!("config.modelConfigRules.{at}")];
        assert_eq!(
            model_rules(&smart, &manual),
            ("Disabled".to_owned(), expected)
        );
    }
}

#[test]
fn the_visualize_migration_is_local_to_each_configuration() {
    let f = Fixture::new();
    for (flag, state) in [(false, State::Disabled), (true, State::Selected)] {
        let data = serde_json::json!({"plugins":{"enabledPlugins":{"visualize@zcode-plugins-official":true},"visualizeDefaultOffMigrated":flag}});
        f.home(".zcode/cli/config.json", &data.to_string());
        let c = personal(&f);
        let key = "plugins.enabledPlugins.visualize@zcode-plugins-official";
        assert_eq!(fact(&c, CONFIG, key).state, state);
    }
}

#[test]
fn two_explicit_hook_switches_contribute_to_the_overall_switch() {
    let f = Fixture::new();
    f.home(".zcode/cli/config.json", r#"{"hooks":{"enabled":true}}"#);
    f.home("repo/.zcode/config.json", r#"{"hooks":{"enabled":false}}"#);
    let c = project(&f);
    for (path, other) in [(CONFIG, PROJECT), (PROJECT, CONFIG)] {
        assert_eq!(
            result(&c, path, "hooks.enabled"),
            ("Selected", "Merged", Some(other))
        );
    }
}

#[test]
fn configured_folders_are_named_by_the_written_path() {
    let f = Fixture::new();
    f.home(
        ".zcode/cli/config.json",
        r#"{"plugins":{"dirs":["./shared/kit"]},"skills":{"roots":["./shared/skills"]}}"#,
    );
    f.home("repo/.zcode/config.json", "{}");
    let c = project(&f);
    assert_eq!(c.listed("Skills"), [(CONFIG, "./shared/skills")]);
    assert_eq!(c.listed("Plugins"), [(CONFIG, "./shared/kit")]);
}

#[test]
fn all_lower_priority_declarations_point_to_the_final_winner() {
    let f = Fixture::new();
    for file in [
        ".zcode/cli/config.json",
        "repo/zcode.json",
        "repo/.zcode/config.json",
    ] {
        f.home(
            file,
            r#"{"hooks":{"timeoutMs":500},"plugins":{"enabledPlugins":{"one":true}}}"#,
        );
    }
    let c = project(&f);
    for key in ["hooks.timeoutMs", "plugins.enabledPlugins.one"] {
        for file in [CONFIG, "~/repo/zcode.json"] {
            assert_eq!(
                result(&c, file, key),
                ("Overridden", "Higher priority", Some(PROJECT))
            );
        }
        assert_eq!(
            result(&c, PROJECT, key),
            ("Selected", "Higher priority", Some("~/repo/zcode.json"))
        );
    }
}

#[test]
fn paths_and_ids_keep_their_spelling_and_find_their_documented_keys() {
    let f = Fixture::new();
    f.home(
        ".zcode/cli/config.json",
        r#"{
       "skills":{"roots":["~/more"],"/a/b.md":{"enable":false}},
       "plugins":{"dirs":["/a/kit"],"enabledPlugins":{"review@team":true}},
       "provider":{"a.*":{"kind":"openai"}}
    }"#,
    );
    let c = personal(&f);
    for (name, key) in [
        ("~/more", "skills.roots"),
        ("skills./a/b.md", "skills.<name>"),
        ("/a/kit", "plugins.dirs"),
        (
            "plugins.enabledPlugins.review@team",
            "plugins.enabledPlugins.<name>",
        ),
        ("provider.a.*", "provider.<name>"),
    ] {
        assert_eq!(setting(&c, CONFIG, name).doc_key.as_deref(), Some(key));
    }
}
