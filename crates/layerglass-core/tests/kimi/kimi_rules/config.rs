//! Settings are checked by section. One error invalidates the entire section.
use super::*;
use layerglass_core::model::declaration::Content;

/// The result with only personal configuration present.
fn written(text: &str) -> Reported {
    let f = Fixture::new();
    f.home(".kimi-code/config.toml", text);
    personal(&f)
}

#[test]
fn every_setting_is_listed_with_its_line_and_no_secret() {
    let c = written(
        "default_model = \"main\"\n\
         [providers.moonshot]\ntype = \"kimi\"\napi_key = \"sk-private-value-0123456789\"\n\
         [models.main]\nprovider = \"moonshot\"\nmodel = \"kimi-k3\"\nmax_context_size = 200000\n\
         [thinking]\neffort = \"high\"\n",
    );
    assert_eq!(result(&c, CONFIG, "default_model"), HERE);
    for (name, text) in [("default_model", "main"), ("thinking.effort", "high")] {
        let row = fact(&c, CONFIG, name);
        let Some(Content::Setting(setting)) = &row.content else {
            panic!("{name}")
        };
        assert_eq!(setting.value.text, text);
        assert!(row.value.is_none());
    }
    let provider = fact(&c, CONFIG, "providers.moonshot");
    assert!(provider.value.is_none());
    assert!(
        provider
            .fields
            .iter()
            .any(|f| f.name == "type" && f.value.text == "kimi")
    );
    let model = fact(&c, CONFIG, "models.main");
    assert!(model.value.is_none());
    let Some(Content::Setting(setting)) = &model.content else {
        panic!()
    };
    assert!(
        setting
            .value
            .entries
            .iter()
            .any(|e| e.name.as_deref() == Some("model") && e.text == "kimi-k3")
    );
    assert_eq!(line(&c, CONFIG, "models.main"), Some(5));
    assert!(!format!("{:?}", c.scan.report()).contains("private-value"));
}

#[test]
fn one_wrong_field_discards_its_section_and_nothing_else() {
    let c = written(
        "[thinking]\neffort = \"high\"\n\
         [loop_control]\nmax_steps_per_turn = \"many\"\nreserved_context_size = 1000\n",
    );
    assert_eq!(result(&c, CONFIG, "loop_control.max_steps_per_turn"), WRONG);
    assert_eq!(line(&c, CONFIG, "loop_control.max_steps_per_turn"), Some(4));
    let other = result(&c, CONFIG, "loop_control.reserved_context_size");
    assert_eq!(other, BESIDE_WRONG);
    assert_eq!(result(&c, CONFIG, "thinking.effort"), HERE);
}

#[test]
fn camel_case_names_are_the_same_settings() {
    let c = written("defaultModel = \"main\"\n[loopControl]\nmaxStepsPerTurn = 5\n");
    assert_eq!(result(&c, CONFIG, "default_model"), HERE);
    assert_eq!(result(&c, CONFIG, "loop_control.max_steps_per_turn"), HERE);
}

#[test]
fn camel_case_uses_the_same_documented_keys_as_snake_case() {
    let snake = written(
        r#"
default_model="demo"
loop_control.max_steps_per_turn=2
services.moonshot_search.base_url="https://example.test"
extra_skill_dirs=["~/shared/skills", "/example-shared/skills"]
extra_agent_dirs=["./@tools/*"]
providers."team@home"={type="openai"}
"#,
    );
    let camel = written(
        r#"
defaultModel="demo"
loopControl.maxStepsPerTurn=2
services.moonshotSearch.baseUrl="https://example.test"
extraSkillDirs=["~/shared/skills", "/example-shared/skills"]
extraAgentDirs=["./@tools/*"]
providers."team@home"={type="openai"}
"#,
    );
    for (name, key) in [
        ("default_model", "default_model"),
        (
            "loop_control.max_steps_per_turn",
            "loop_control.max_steps_per_turn",
        ),
        (
            "services.moonshot_search.base_url",
            "services.moonshot_search.base_url",
        ),
        ("~/shared/skills", "extra_skill_dirs"),
        ("/example-shared/skills", "extra_skill_dirs"),
        ("./@tools/*", "extra_agent_dirs"),
        ("providers.team@home", "providers.<name>"),
    ] {
        for config in [&snake, &camel] {
            let Some(Content::Setting(setting)) = &fact(config, CONFIG, name).content else {
                panic!("missing description for setting {name}");
            };
            assert_eq!(setting.doc_key.as_deref(), Some(key), "{name}");
        }
    }
}

#[test]
fn unknown_and_retired_settings_are_not_reported_as_used() {
    let c = written("future = 1\n[loop_control]\nmax_steps_per_run = 5\nunheard_of = 1\n");
    let unknown = ("Declared", "Loading not checked", None);
    assert_eq!(result(&c, CONFIG, "future"), unknown);
    assert_eq!(result(&c, CONFIG, "loop_control.unheard_of"), unknown);
    assert_eq!(
        result(&c, CONFIG, "loop_control.max_steps_per_run"),
        ("Disabled", "Not read", None)
    );
}

#[test]
fn a_syntax_error_is_located_and_never_quotes_the_file() {
    let c = written("default_model = \"main\"\napi_key = 'private-value'\n[broken\n");
    let file = &c.files[0];
    assert!(c.incomplete);
    assert_eq!(c.first(file).state, State::Invalid);
    assert_eq!(
        c.entries(file).next().unwrap().lines.as_ref().unwrap().from,
        3
    );
    assert_eq!(c.entries(file).count(), 1);
    assert!(!format!("{:?}", c.scan.report()).contains("private-value"));
}

#[test]
fn permission_rules_are_tables_and_a_plain_text_rule_breaks_the_section() {
    let c = written(
        "[permission]\n\
         deny = [{ tool = \"Bash\", match = \"rm *\" }]\n\
         allow = [{ pattern = \"Read\" }]\n",
    );
    assert_eq!(result(&c, CONFIG, "permission.deny"), HERE);
    assert_eq!(result(&c, CONFIG, "permission.allow"), HERE);

    let c = written("[permission]\ndeny = [\"Bash(rm *)\"]\nallow = [{ pattern = \"Read\" }]\n");
    assert_eq!(result(&c, CONFIG, "permission.deny"), WRONG);
    assert_eq!(result(&c, CONFIG, "permission.allow"), BESIDE_WRONG);

    // A pattern with an unmatched opening parenthesis is also invalid.
    let c = written("[permission]\ndeny = [{ pattern = \"Bash(rm\" }]\n");
    assert_eq!(result(&c, CONFIG, "permission.deny"), WRONG);
}

#[test]
fn hooks_run_together_or_not_at_all() {
    let c = written(
        "[[hooks]]\nevent = \"PreToolUse\"\nmatcher = \"Bash\"\ncommand = \"check\"\n\
         [[hooks]]\nevent = \"Stop\"\ncommand = \"notify\"\n",
    );
    assert_eq!(result(&c, CONFIG, "PreToolUse"), HERE);
    assert_eq!(
        match &fact(&c, CONFIG, "PreToolUse").content {
            Some(Content::Hook(h)) => h.matcher.as_deref(),
            _ => panic!(),
        },
        Some("Bash")
    );
    assert_eq!(line(&c, CONFIG, "Stop"), Some(5));

    let c = written(
        "[[hooks]]\nevent = \"PreToolUse\"\ncommand = \"check\"\n\
         [[hooks]]\nevent = \"Stop\"\n",
    );
    assert_eq!(result(&c, CONFIG, "Stop"), WRONG);
    assert_eq!(result(&c, CONFIG, "PreToolUse"), BESIDE_WRONG);

    // Use a single table where a list is expected.
    let c = written("[hooks]\nevent = \"Stop\"\ncommand = \"notify\"\n");
    assert_eq!(result(&c, CONFIG, "hooks"), WRONG);
    assert_eq!(line(&c, CONFIG, "hooks"), Some(1));
}

#[test]
fn the_newer_section_name_wins_field_by_field() {
    let c = written(
        "[background]\nkeep_alive_on_exit = true\nkill_grace_period_ms = 5\n\
         [task]\nkeep_alive_on_exit = false\n",
    );
    assert_eq!(
        result(&c, CONFIG, "task.keep_alive_on_exit"),
        ("Selected", "Higher priority", Some(CONFIG))
    );
    assert_eq!(result(&c, CONFIG, "background.kill_grace_period_ms"), HERE);
    let old = fact(&c, CONFIG, "background.keep_alive_on_exit");
    assert_eq!(
        (old.state, old.reason),
        (State::Overridden, Reason::HigherPriority)
    );
}

#[test]
fn local_permission_rules_wait_for_trust_but_folders_do_not() {
    const LOCAL: &str = "~/repo/.kimi-code/local.toml";
    let f = Fixture::new();
    f.home("other/file", "example");
    f.home(
        "repo/.kimi-code/local.toml",
        "[workspace]\nadditional_dir = [\"../other\"]\n\
         [[permission.rules]]\ndecision = \"allow\"\npattern = \"Read\"\n",
    );
    let c = project(&f);
    assert_eq!(result(&c, LOCAL, "workspace.additional_dir"), HERE);
    assert_eq!(
        result(&c, LOCAL, "permission.rules"),
        ("Unconfirmed", "Trust required", None)
    );
    trust(&f, "repo");
    assert_eq!(result(&project(&f), LOCAL, "permission.rules"), HERE);

    f.home(
        "repo/.kimi-code/local.toml",
        "[workspace]\nadditional_dir = \"../other\"\n\
         [[permission.rules]]\ndecision = \"allow\"\npattern = \"Read\"\n",
    );
    let c = project(&f);
    assert_eq!(result(&c, LOCAL, "workspace.additional_dir"), WRONG);
    assert_eq!(result(&c, LOCAL, "permission.rules"), BESIDE_WRONG);
}

#[test]
fn a_project_has_no_config_file_of_its_own() {
    let f = Fixture::new();
    f.home("repo/.kimi-code/config.toml", "default_model = \"other\"\n");
    assert!(!registered(&project(&f), "~/repo/.kimi-code/config.toml"));
}

#[test]
fn kimi_explains_all_three_domains_and_the_documented_hook_events() {
    use layerglass_core::model::{ConfigDomain, FieldOwner, ToolId};
    use layerglass_core::{field_sentence, hook_events, setting_sentence, setting_topics};
    let tool = ToolId::try_from("kimiCode".to_string()).unwrap();
    assert_eq!(setting_topics(tool).len(), 16);
    for (domain, key) in [
        (ConfigDomain::Config, "services.moonshot_search.base_url"),
        (ConfigDomain::Config, "workspace.additional_dir"),
        (ConfigDomain::Config, "extra_skill_dirs"),
        (ConfigDomain::Config, "extra_agent_dirs"),
        (ConfigDomain::Requirements, "hooks.disabled"),
        (ConfigDomain::Terminal, "transcript.thinking"),
    ] {
        let sentence = setting_sentence(tool, domain, key).unwrap();
        assert!(!sentence.zh.is_empty() && !sentence.en.is_empty());
    }
    assert!(field_sentence(tool, FieldOwner::Provider, "api_key_env").is_some());
    let events = hook_events(tool);
    assert_eq!(events.len(), 20);
    assert_eq!(events[0].name, "UserPromptSubmit");
    assert!(events.iter().all(|event| event.sentence.is_some()));
}

const TUI: &str = "~/.kimi-code/tui.toml";

#[test]
fn sections_list_nested_keys_and_preserve_unknown_names() {
    let c = written(
        r#"
"$schema" = "none"
database.base = true
database.search = true
default_thinking = true
thinking.mode = "off"
workspace.additional_dir = ["oops"]
services.moonshot_search.base_url = "https://example.test"
services.moonshot_search.custom_headers.region = "test"
services.moonshot_search.unknown = 10
experimental.cli.notify_user = true
experimental.cli.fake = false
skills.config = [{ name = "demo", enabled = false }]
"#,
    );
    for key in [
        "database.base",
        "services.moonshot_search.base_url",
        "services.moonshot_search.custom_headers.region",
        "skills.config",
    ] {
        assert_eq!(result(&c, CONFIG, key), HERE);
    }
    for key in [
        "default_thinking",
        "thinking.mode",
        "database.search",
        "workspace.additional_dir",
    ] {
        assert_eq!(result(&c, CONFIG, key), ("Disabled", "Not read", None));
    }
    for key in ["services.moonshot_search.unknown", "experimental.cli.fake"] {
        assert_eq!(
            result(&c, CONFIG, key),
            ("Declared", "Loading not checked", None)
        );
    }
    assert!(c.listed("Settings").contains(&(CONFIG, "skills.config")));
    assert!(!c.items.iter().any(|item| item.name == "$schema"));
    assert_eq!(
        result(&c, CONFIG, "experimental.cli.notify_user"),
        ("Unconfirmed", "Entry point required", None)
    );
}

#[test]
fn secondary_model_names_and_directory_paths_each_have_their_own_entry() {
    let f = Fixture::new();
    f.home(
        ".kimi-code/config.toml",
        r#"
extra_skill_dirs = ["./shared/skills"]
extra_agent_dirs = ["./shared/agents"]
[secondary_model.models]
demo = { description = "test" }
[providers]
demo = {api_key_env = "TEST_KEY"}
"#,
    );
    let c = personal(&f);
    assert!(c.listed("Skills").contains(&(CONFIG, "./shared/skills")));
    assert!(c.listed("Agents").contains(&(CONFIG, "./shared/agents")));
    assert_eq!(result(&c, CONFIG, "secondary_model.models.demo"), HERE);
    assert_eq!(
        result(&c, CONFIG, "providers.demo"),
        ("Unconfirmed", "Runtime required", None)
    );
}

#[test]
fn terminal_preferences_distinguish_field_fallback_from_file_rejection() {
    let f = Fixture::new();
    f.home(
        ".kimi-code/tui.toml",
        "theme='auto'\nwheel_scroll_lines=0\ntranscript.thinking=2\nmarkdown.mermaid='never'\n",
    );
    let c = personal(&f);
    for key in [
        "wheel_scroll_lines",
        "transcript.thinking",
        "markdown.mermaid",
    ] {
        assert_eq!(result(&c, TUI, key), WRONG);
    }
    assert_eq!(result(&c, TUI, "theme"), HERE);
    f.home(
        ".kimi-code/tui.toml",
        "theme='auto'\nnotifications.enabled=2\n",
    );
    let c = personal(&f);
    assert_eq!(result(&c, TUI, "notifications.enabled"), WRONG);
    assert_eq!(result(&c, TUI, "theme"), BESIDE_WRONG);
}

#[test]
fn local_only_reads_legacy_directories_and_persisted_rules() {
    let f = Fixture::new();
    let path = "~/repo/.kimi-code/local.toml";
    f.home("repo/.kimi-code/local.toml","default_model='oops'\nfuture=true\nworkspace.additional_dir=[]\npermission.rules='wrong'\npermission.ask=[]\n");
    let c = project(&f);
    assert_eq!(
        result(&c, path, "future"),
        ("Declared", "Loading not checked", None)
    );
    for key in ["default_model", "permission.ask"] {
        assert_eq!(result(&c, path, key), ("Disabled", "Not read", None));
    }
    assert_eq!(result(&c, path, "workspace.additional_dir"), HERE);
    assert_eq!(result(&c, path, "permission.rules"), WRONG);
}

#[test]
fn terminal_switches_follow_main_preferences() {
    let f = Fixture::new();
    f.home(
        ".kimi-code/config.toml",
        "disable_feedback_survey=false\nauto_session_title=false\n",
    );
    f.home(".kimi-code/tui.toml","disable_feedback_survey=true\nauto_session_title=true\ntui_mode='regular'\ncopy_on_select=true\n");
    let c = personal(&f);
    assert_eq!(
        result(&c, TUI, "disable_feedback_survey"),
        ("Overridden", "Higher priority", Some(CONFIG))
    );
    assert_eq!(
        result(&c, TUI, "auto_session_title"),
        ("Disabled", "Switched off", Some(CONFIG))
    );
    assert_eq!(
        result(&c, TUI, "copy_on_select"),
        ("Disabled", "Switched off", Some(TUI))
    );
}

#[test]
fn every_bad_key_is_distinguished_from_valid_siblings() {
    let c = written("thinking.enabled=1\nthinking.effort=2\nthinking.keep='all'\n");
    for key in ["thinking.enabled", "thinking.effort"] {
        assert_eq!(result(&c, CONFIG, key), WRONG);
    }
    assert_eq!(result(&c, CONFIG, "thinking.keep"), BESIDE_WRONG);
    let f = Fixture::new();
    f.home(
        ".kimi-code/tui.toml",
        "theme=3\ncopy_on_select='yes'\neditor.command='vi'\n",
    );
    let c = personal(&f);
    for key in ["theme", "copy_on_select"] {
        assert_eq!(result(&c, TUI, key), WRONG);
    }
    assert_eq!(result(&c, TUI, "editor.command"), BESIDE_WRONG);
}

#[test]
fn unused_project_permission_fields_do_not_break_persisted_rules() {
    let f = Fixture::new();
    trust(&f, "repo");
    f.home(
        "repo/.kimi-code/local.toml",
        "permission.rules=[{pattern='Edit',decision='deny'}]\npermission.ask=42",
    );
    let c = project(&f);
    let path = "~/repo/.kimi-code/local.toml";
    assert_eq!(
        result(&c, path, "permission.ask"),
        ("Disabled", "Not read", None)
    );
    assert_eq!(result(&c, path, "permission.rules"), HERE);
}

#[test]
fn registry_credentials_take_precedence_and_conflicts_only_affect_the_named_entry() {
    let c = written(
        r#"
provider_registries.local={url="https://example.test",api_key="example"}
provider_registries.external={url="https://example.test",api_key_env="EXAMPLE_VAR"}
providers.copy={registry="local",api_key_env="EXAMPLE_VAR"}
providers.from_env={registry="external",api_key="copy"}
providers.missing={registry="unknown"}
providers.conflict={api_key="example",api_key_env="EXAMPLE_VAR"}
providers.blank={api_key_env=""}
models.blank={model=" "}
models.both={model="model",api_key="example",oauth={storage="file",key="example"}}
models.working={model="demo"}
"#,
    );
    for key in ["providers.copy", "providers.blank", "models.working"] {
        assert_eq!(result(&c, CONFIG, key), HERE, "{key}");
    }
    for key in ["providers.from_env", "provider_registries.external"] {
        assert_eq!(
            result(&c, CONFIG, key),
            ("Unconfirmed", "Runtime required", None),
            "{key}"
        );
    }
    for key in [
        "providers.missing",
        "providers.conflict",
        "models.blank",
        "models.both",
    ] {
        assert_eq!(result(&c, CONFIG, key), WRONG, "{key}");
    }
}
