use super::*;
use layerglass_core::model::declaration::{Category, Reason::*, State::*};

const CLI: &str = "~/.config/opencode/cli.json";

fn cli(text: &str) -> Reported {
    let f = Fixture::new();
    f.home(&CLI[2..], text);
    personal(&f)
}

#[test]
fn only_global_cli_is_loaded_and_unknown_settings_remain_declared() {
    let f = Fixture::new();
    f.home(&CLI[2..],r#"{"theme":{"name":"light","mode":"dark","future":true},"madeUp":true,"$schema":"schema","mouse":true,"plugins":["test",{"package":"second"}]}"#);
    f.home("repo/.opencode/cli.json", r#"{"mouse":false}"#);
    let c = project(&f);
    assert!(
        c.files
            .iter()
            .all(|f| f.path != "~/repo/.opencode/cli.json")
    );
    for name in ["theme.name", "theme.mode", "mouse"] {
        assert_eq!(result(&c, CLI, name), ("Selected", "Declared here", None));
        assert_eq!(fact(&c, CLI, name).category, Category::TerminalSettings);
    }
    for name in ["madeUp", "theme.future", "test", "second"] {
        assert_eq!(fact(&c, CLI, name).state, Declared);
    }
    assert!(c.items.iter().all(|i| i.name != "$schema"));
}

#[test]
fn one_bad_current_key_rejects_the_whole_cli_file() {
    for bad in [
        r#""attention":{"volume":1.1}"#,
        r#""keybinds":{"app.exit":true}"#,
        r#""tabs":{"mode":"auto","enabled":1}"#,
        r#""mini":{"replay_limit":0}"#,
        r#""theme":"dark""#,
        r#""plugins":[{"package":false}]"#,
    ] {
        let c = cli(&format!(r#"{{"mouse":true,{bad}}}"#));
        assert_eq!(
            result(&c, CLI, "mouse"),
            ("Disabled", "Invalid sibling", None),
            "{bad}"
        );
        assert!(c.items.iter().any(|i| declaration(i).state == Invalid));
    }
}

#[test]
fn tabs_copy_and_bindings_prefer_current_names() {
    let c = cli(
        r#"{"tabs":{"enabled":false,"mode":"auto"},"terminal":{"copy_on_select":false,"copy":"both"},"keybinds":{"app_exit":"ctrl+x","app.exit":"ctrl+q","command_list":"ctrl+p","leader":"ctrl+e","app_heap_snapshot":"none","madeUp":2}}"#,
    );
    for name in [
        "tabs.enabled",
        "terminal.copy_on_select",
        "keybinds.app_exit",
    ] {
        assert_eq!(
            result(&c, CLI, name),
            ("Overridden", "Higher priority", Some(CLI))
        );
    }
    for name in [
        "tabs.mode",
        "terminal.copy",
        "keybinds.app.exit",
        "keybinds.command_list",
        "keybinds.leader",
    ] {
        assert_eq!(fact(&c, CLI, name).state, Selected, "{name}");
    }
    for name in ["keybinds.app_heap_snapshot", "keybinds.madeUp"] {
        assert_eq!(result(&c, CLI, name), ("Disabled", "Not read", None));
    }
}

#[test]
fn cli_can_migrate_copy_and_legacy_shortcuts_but_ignores_a_bad_copy_toggle() {
    let c = cli(
        r#"{"tabs":{"enabled":true},"terminal":{"copy_on_select":true},"keybinds":{"app_exit":[{"name":"x","ctrl":true},{"key":"z","event":"release"}],"input.undo":false}}"#,
    );
    for name in [
        "tabs.enabled",
        "terminal.copy_on_select",
        "keybinds.app_exit",
        "keybinds.input.undo",
    ] {
        assert_eq!(fact(&c, CLI, name).state, Selected);
    }
    let c = cli(r#"{"mouse":true,"terminal":{"copy_on_select":"yes"}}"#);
    assert_eq!(fact(&c, CLI, "mouse").state, Selected);
    assert_eq!(
        fact(&c, CLI, "terminal.copy_on_select").reason,
        InvalidDeclaration
    );
}

#[test]
fn failed_migration_falls_back_to_current_keys_in_the_original_file() {
    let c = cli(
        r#"{"mouse":true,"tabs":{"enabled":false},"terminal":{"copy_on_select":true},"keybinds":{"app_exit":1,"command_list":"ctrl+p","input.undo":false}}"#,
    );
    assert_eq!(
        fact(&c, CLI, "keybinds.app_exit").reason,
        InvalidDeclaration
    );
    for name in ["terminal.copy_on_select", "keybinds.command_list"] {
        assert_eq!(fact(&c, CLI, name).reason, InvalidSibling);
    }
    for name in ["mouse", "tabs.enabled", "keybinds.input.undo"] {
        assert_eq!(fact(&c, CLI, name).state, Selected);
    }
}

#[test]
fn legacy_tui_lists_candidates_only_when_cli_is_absent() {
    let f = Fixture::new();
    let old = "~/.config/opencode/tui.json";
    f.home(&old[2..],r#"{"theme":"dark","cursor":{"style":"line"},"keybinds":{"app_exit":"ctrl+q"},"madeUp":"x"}"#);
    let c = personal(&f);
    for name in ["theme", "cursor.style", "keybinds.app_exit", "madeUp"] {
        assert_eq!(
            result(&c, old, name),
            ("Declared", "Loading not checked", None)
        );
    }
    f.home(&CLI[2..], "{}");
    let c = personal(&f);
    assert_eq!(fact(&c, old, "tui.json").reason, NotRead);
    assert!(c.items.iter().all(|i| i.name != "keybinds.app_exit"));
}

#[test]
fn empty_or_malformed_plugin_lists_stay_in_the_plugin_category() {
    for (value, state) in [("[]", Declared), ("42", Invalid)] {
        let c = cli(&format!(r#"{{"plugins":{value}}}"#));
        let entry = fact(&c, CLI, "plugins");
        assert_eq!(entry.category, Category::Plugins);
        assert_eq!(entry.state, state);
    }
}

#[test]
fn migrated_terminal_keys_use_documented_names_and_original_values() {
    use layerglass_core::model::declaration::Content;
    let c = cli(
        r#"{"terminal":{"copy_on_select":false},"keybinds":{"app_exit":"ctrl+q","input.undo":"ctrl+z"},"experimental":{"a.b":true}}"#,
    );
    for (name, key, value) in [
        ("terminal.copy_on_select", "terminal.copy", "false"),
        ("keybinds.app_exit", "keybinds.<name>", "ctrl+q"),
        ("keybinds.input.undo", "keybinds.<name>", "ctrl+z"),
        ("experimental.a.b", "experimental.<name>", "true"),
    ] {
        let Some(Content::Setting(setting)) = &fact(&c, CLI, name).content else {
            panic!("{name}")
        };
        assert_eq!(setting.doc_key.as_deref(), Some(key), "{name}");
        assert_eq!(setting.value.text, value, "{name}");
    }
}
