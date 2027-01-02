//! Checks how the app saves appearance and the last setup shown for each tool. A temporary data
//! directory simulates relaunching and restoring defaults for a missing or corrupt file.

mod test_mac;

use std::collections::HashMap;
use std::fs;

use layerglass_app::{Appearance, Preferences};
use layerglass_core::model::{ShownSetup, ToolId};
use test_mac::Mac;

#[test]
fn preference_watch_list_contains_only_the_two_documented_keys() {
    assert_eq!(
        layerglass_app::system_preference_keys(),
        HashMap::from([(
            "com.openai.codex".to_owned(),
            vec![
                "config_toml_base64".to_owned(),
                "requirements_toml_base64".to_owned(),
            ],
        )])
    );
}

#[test]
fn nothing_saved_reads_as_the_first_setups_and_the_systems_appearance() {
    let mac = Mac::new();
    assert_eq!(mac.preferences(), Preferences::default());
    assert_eq!(Preferences::default().appearance, Appearance::System);
    assert!(!mac.data.exists(), "reading writes nothing");
}

#[test]
fn saved_preferences_are_read_after_a_restart() {
    let mac = Mac::new();
    let saved = Preferences {
        selected_tool: Some(layerglass_core::model::ToolId::Codex),
        shown: vec![ShownSetup {
            tool: ToolId::ClaudeCode,
            setup: "claudeCode:/somewhere/orca".to_owned(),
        }],
        appearance: Appearance::Dark,
    };
    mac.save_preferences(&saved).expect("saved");
    assert_eq!(mac.preferences(), saved);
    // Preferences and folder registrations share a data directory. No uncommitted temporary files
    // should remain after a write.
    assert!(mac.data.join("preferences.json").is_file());
    assert!(!mac.data.join("preferences.json.next").exists());
}

#[test]
fn a_broken_or_partial_file_reads_as_the_defaults_for_what_is_missing() {
    let mac = Mac::new();
    fs::create_dir_all(&mac.data).expect("data folder");
    fs::write(mac.data.join("preferences.json"), "{ not json").expect("broken file");
    assert_eq!(mac.preferences(), Preferences::default());
    // Older preferences with only an appearance setting should preserve it and select the first
    // setup for each tool.
    fs::write(
        mac.data.join("preferences.json"),
        r#"{ "appearance": "light" }"#,
    )
    .expect("partial file");
    let read = mac.preferences();
    assert_eq!(read.appearance, Appearance::Light);
    assert!(read.shown.is_empty());
}

#[test]
fn a_broken_file_is_set_aside_before_saving_over_it() {
    let mac = Mac::new();
    fs::create_dir_all(&mac.data).expect("data folder");
    let file = mac.data.join("preferences.json");
    let aside = mac.data.join("preferences.json.unreadable");
    fs::write(&file, "{ not json").expect("broken file");
    let saved = Preferences {
        selected_tool: Some(layerglass_core::model::ToolId::Codex),
        shown: Vec::new(),
        appearance: Appearance::Light,
    };
    mac.save_preferences(&saved).expect("saved");
    assert_eq!(fs::read_to_string(&aside).expect("set aside"), "{ not json");
    assert_eq!(mac.preferences(), saved);
    // Rewriting a preferences file that loaded successfully should preserve any copy already set
    // aside.
    mac.save_preferences(&Preferences::default())
        .expect("saved again");
    assert_eq!(
        fs::read_to_string(&aside).expect("still there"),
        "{ not json"
    );
}

#[test]
fn unknown_window_fields_do_not_disable_configuration_or_erase_appearance() {
    let mac = Mac::new();
    fs::create_dir_all(&mac.data).unwrap();
    let path = mac.data.join("preferences.json");
    fs::write(
        &path,
        r#"{"appearance":"dark","modules":{"configuration":false}}"#,
    )
    .unwrap();
    let saved = mac.preferences();
    assert_eq!(saved.appearance, Appearance::Dark);
    mac.save_preferences(&saved).unwrap();
    let restored: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert!(restored.get("modules").is_none());
    assert_eq!(restored["appearance"], "dark");
}

#[test]
fn a_future_tool_only_resets_its_own_selection_and_keeps_the_rest_after_restart() {
    let mac = Mac::new();
    fs::create_dir_all(&mac.data).unwrap();
    let path = mac.data.join("preferences.json");
    let raw = r#"{
        "appearance":"dark",
        "selectedTool":"futureClient",
        "shown":[
            {"tool":"openCode","setup":"first"},
            {"tool":"futureClient","setup":"unavailable"},
            {"tool":"codex","setup":"second"}
        ]
    }"#;
    fs::write(&path, raw).unwrap();
    let saved = mac.preferences();
    assert_eq!(saved.appearance, Appearance::Dark);
    assert_eq!(saved.selected_tool, None);
    assert_eq!(
        saved.shown,
        [
            ShownSetup {
                tool: ToolId::try_from("openCode".to_owned()).unwrap(),
                setup: "first".into(),
            },
            ShownSetup {
                tool: ToolId::Codex,
                setup: "second".into(),
            },
        ]
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), raw);
    mac.save_preferences(&saved).unwrap();
    assert_eq!(mac.preferences(), saved);
    assert!(!mac.data.join("preferences.json.unreadable").exists());
}

#[test]
fn unknown_native_ids_never_write_an_empty_key_or_replace_valid_selections() {
    let mac = Mac::new();
    let invalid = ToolId { code: u32::MAX };
    let known = ShownSetup {
        tool: ToolId::Codex,
        setup: "retained".into(),
    };
    let preferences = Preferences {
        appearance: Appearance::Light,
        selected_tool: Some(invalid),
        shown: vec![
            ShownSetup {
                tool: invalid,
                setup: "omitted".into(),
            },
            known.clone(),
        ],
    };
    mac.save_preferences(&preferences).unwrap();
    let stored = fs::read(mac.data.join("preferences.json")).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&stored).unwrap();
    assert!(json.get("selectedTool").is_none());
    assert_eq!(
        json["shown"],
        serde_json::json!([{"tool":"codex","setup":"retained"}])
    );
    assert_eq!(
        mac.preferences(),
        Preferences {
            appearance: Appearance::Light,
            selected_tool: None,
            shown: vec![known],
        }
    );
}

#[test]
fn ignoring_unregistered_names_does_not_accept_malformed_preferences() {
    for invalid in [
        r#"{"selectedTool":12}"#,
        r#"{"shown":[{"tool":"codex","setup":false}]}"#,
        r#"{"shown":[{"tool":null,"setup":"invalid"}]}"#,
    ] {
        assert!(serde_json::from_str::<Preferences>(invalid).is_err());
    }
}
