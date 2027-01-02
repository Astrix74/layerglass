//! Compares Layerglass with five tools' own results for each fictional configuration. The results
//! were collected in an offline sandbox and saved in `native_checks`. These tests read only the
//! records and never start the tools. The procedure is in `docs/testing.md`.

use crate::fixtures::Fixture;
use crate::reported::{Reported, declaration, read};
use layerglass_core::model::FileState;
use serde_json::Value;

const SKILL: &str = "---\nname: marker\ndescription: example\n---\nbody";

/// One tool's records and the method for determining whether it accepted a configuration.
struct Tool {
    name: &'static str,
    recorded: &'static str,
    /// The directory containing the main configuration and the other files it references.
    folder: &'static str,
    /// Populates a fictional home folder. The last two arguments are the configuration and the
    /// program version that produced the result.
    put: fn(&Fixture, &str, &str),
    /// Whether Layerglass considers the configuration accepted. Absent if the result is
    /// inconclusive.
    accepts: fn(&Reported) -> Option<bool>,
}

/// Compares each configuration. A `note` explains any intentional difference from the tool's
/// behavior.
fn compare(tool: &Tool) {
    let recorded: Value = serde_json::from_str(tool.recorded).unwrap();
    let version = recorded["program"].as_str().unwrap();
    let version = version.rsplit(' ').next().unwrap();
    let mut wrong = Vec::new();
    for case in recorded["cases"].as_array().unwrap() {
        let config = case["config"].as_str().unwrap();
        let accepted = case["accepted"].as_bool().unwrap();
        let f = Fixture::new();
        (tool.put)(&f, config, version);
        for (name, text) in case["files"].as_object().into_iter().flatten() {
            f.home(&format!("{}/{name}", tool.folder), text.as_str().unwrap());
        }
        let judged = (tool.accepts)(&read(&f, tool.name, None));
        let judged = judged.unwrap_or_else(|| panic!("{}: {config}", tool.name));
        if (judged == accepted) == case["note"].is_string() {
            wrong.push(format!("{accepted}\t{config}\t{}", case["files"]));
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", tool.name, wrong.join("\n"));
}

/// Checks that no entry is invalid. Returns no result if the configuration wasn't read.
fn nothing_invalid(c: &Reported) -> Option<bool> {
    let read = c.files.iter().all(|file| file.state == FileState::Text);
    let mut states = c.items.iter().map(|item| declaration(item).state.key());
    read.then(|| states.all(|state| state != "Invalid"))
}

/// Checks whether the marker skill takes effect as usual or is disabled for `reason`.
fn marker(c: &Reported, reason: &str) -> Option<bool> {
    let item = c.items.iter().find(|item| item.name == "marker").unwrap();
    match declaration(item).reason.key() {
        "Declared here" => Some(false),
        found => (found == reason).then_some(true),
    }
}

#[test]
fn kimi_configurations_are_judged_like_kimi_doctor() {
    compare(&Tool {
        name: "Kimi Code",
        recorded: include_str!("../native_checks/kimi.json"),
        folder: ".kimi-code",
        put: |f, config, _| {
            f.home(".kimi-code/config.toml", config);
        },
        accepts: nothing_invalid,
    });
}

#[test]
fn opencode_values_are_used_like_opencode_debug_config() {
    compare(&Tool {
        name: "OpenCode",
        recorded: include_str!("../native_checks/opencode.json"),
        folder: ".config/opencode",
        put: |f, config, _| {
            f.home(".config/opencode/opencode.json", config);
        },
        accepts: nothing_invalid,
    });
}

#[test]
fn zcode_uses_or_ignores_the_whole_configuration_like_zcode() {
    compare(&Tool {
        name: "ZCode",
        recorded: include_str!("../native_checks/zcode.json"),
        folder: ".zcode/cli",
        put: |f, config, _| {
            f.home(".zcode/skills/marker/SKILL.md", SKILL);
            let mut data: Value = serde_json::from_str(config).unwrap();
            let skill = f.path(".zcode/skills/marker/SKILL.md");
            data["skill"][skill.to_str().unwrap()] = serde_json::json!({ "enable": false });
            f.home(".zcode/cli/config.json", &data.to_string());
        },
        // The switch that disables the skill works only if the entire configuration takes effect.
        accepts: |c| marker(c, "Switched off"),
    });
}

#[test]
fn antigravity_settings_are_judged_like_agy() {
    compare(&Tool {
        name: "Antigravity CLI",
        recorded: include_str!("../native_checks/antigravity.json"),
        folder: ".gemini/antigravity-cli",
        put: |f, config, _| {
            f.home(".gemini/antigravity-cli/settings.json", config);
        },
        accepts: nothing_invalid,
    });
}

#[test]
fn openclaw_configurations_are_refused_like_openclaw_config_validate() {
    compare(&Tool {
        name: "OpenClaw",
        recorded: include_str!("../native_checks/openclaw.json"),
        folder: ".openclaw",
        put: |f, config, version| {
            f.home(
                ".npm-global/lib/node_modules/openclaw/package.json",
                &format!(r#"{{"name":"openclaw","version":"{version}"}}"#),
            );
            f.home(".openclaw/skills/marker/SKILL.md", SKILL);
            f.home(".openclaw/openclaw.json", config);
        },
        accepts: |c| marker(c, "Invalid sibling").map(|refused| !refused),
    });
}
