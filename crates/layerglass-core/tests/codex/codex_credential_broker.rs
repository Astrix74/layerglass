use crate::fixtures::Fixture;
use base64::{Engine, engine::general_purpose::STANDARD};
use layerglass_core::{
    PreferenceKey, PreferenceValue, Preferences, Scan,
    model::{ConfigIgnored, Detail, Item, ProjectSettings, SettingExclusion, Source, ToolId},
    scan, scan_with_preferences,
};
use std::sync::Arc;

const ON: &str = "[features.network_proxy]\ncredential_broker=true\nenabled=true\n";
const OFF: &str = "[features.network_proxy]\ncredential_broker=true\n";
const SHELL: &str = "features.shell_snapshot";
const PROFILE: &str = "shell_environment_policy.experimental_use_profile";

fn read(machine: &str, user: &str, admin: &str, requirements: &str, project: &str) -> Scan {
    let f = Fixture::new();
    for (file, content) in [
        ("config.toml", machine),
        ("managed_config.toml", admin),
        ("requirements.toml", requirements),
    ] {
        if !content.is_empty() {
            f.system(&format!("etc/codex/{file}"), content);
        }
    }
    f.home(
        ".codex/config.toml",
        &format!(
            "{user}\n[projects.\"{}\"]\ntrust_level=\"trusted\"\n",
            f.path("app").display()
        ),
    );
    f.home("app/.codex/config.toml", project);
    scan(&f.roots)
}

fn inspect<'a>(scan: &'a Scan, name: &str, ignored: bool) -> (&'a Item, &'a ProjectSettings) {
    let setup = &scan
        .report()
        .tools
        .iter()
        .find(|t| t.id == ToolId::Codex)
        .unwrap()
        .setups[0];
    let project = &setup.projects[0];
    let settings = project.settings.as_ref().unwrap();
    let row = project
        .kinds
        .iter()
        .flat_map(|k| &k.items)
        .find(|i| i.name == name)
        .unwrap_or_else(|| panic!("{name}"));
    let Detail::ConfigKey(key) = &row.detail else {
        panic!()
    };
    assert_eq!(
        key.ignored,
        ignored.then_some(ConfigIgnored::NotInProject),
        "{name}"
    );
    assert_eq!(
        settings
            .not_counted
            .iter()
            .find(|r| r.item == row.id)
            .map(|r| r.reason.clone()),
        ignored.then_some(SettingExclusion::Codex {
            reason: ConfigIgnored::NotInProject
        }),
        "{name}"
    );
    assert_eq!(
        settings.merged.iter().any(|m| m.all.contains(&row.id)),
        !ignored,
        "{name}"
    );
    (row, settings)
}

fn check(scan: &Scan, name: &str, ignored: bool) {
    let (row, settings) = inspect(scan, name, ignored);
    let merged = settings.merged.iter().find(|m| m.key == name);
    if !ignored {
        let m = merged.unwrap();
        assert_eq!(m.winner, row.id);
        assert_eq!(
            m.value.as_ref().unwrap().written.as_ref().unwrap().file,
            row.file
        );
        let Detail::ConfigKey(key) = &row.detail else {
            panic!()
        };
        assert_eq!(m.value.as_ref().unwrap().text, key.value.text);
    } else if let Some(m) = merged {
        assert_ne!(m.winner, row.id);
    }
}

#[test]
fn only_trusted_layers_and_requirements_decide_broker_state() {
    let mask = "[features]\ncredential_masking=true\n";
    for (machine, user, admin, required, state) in [
        ("", "", "", "", None),
        (
            "",
            "[features.network_proxy]\ncredential_broker=false\nenabled=true",
            "",
            "[features]\nnetwork_proxy=true",
            None,
        ),
        ("", OFF, "", "", Some(false)),
        (ON, "", "", "", Some(true)),
        ("", ON, "", "", Some(true)),
        ("", OFF, ON, "", Some(true)),
        ("", ON, "", "[features]\nnetwork_proxy=false", Some(false)),
        ("", OFF, "", "[features]\nnetwork_proxy=true", Some(true)),
        ("", mask, "", "", Some(true)),
        ("", mask, "", "[features]\ncredential_masking=false", None),
        (
            "",
            "",
            "",
            "[features]\ncredential_masking=true\nnetwork_proxy=false",
            Some(true),
        ),
        ("", ON, "", "[network_proxy]\nenabled=false", Some(false)),
        (
            "",
            mask,
            "",
            "[experimental_network]\nenabled=false",
            Some(false),
        ),
        (
            "",
            ON,
            "",
            "[permissions.network]\nenabled=false",
            Some(false),
        ),
        ("", ON, "", "[network]\nenabled=false", Some(true)),
    ] {
        let active = state == Some(true);
        let project = "[features]\nshell_snapshot=true\n[features.network_proxy]\nenabled=false\ncredential_broker=true\n[shell_environment_policy]\nexperimental_use_profile=true\n[shell_environment_policy.set]\nBash_Env='test'\nNORMAL='ok'\n";
        let result = read(machine, user, admin, required, project);
        check(&result, SHELL, active);
        check(&result, PROFILE, active);
        check(&result, "shell_environment_policy.set.Bash_Env", active);
        check(&result, "shell_environment_policy.set.NORMAL", false);
        check(&result, "features.network_proxy.credential_broker", true);
        inspect(&result, "features.network_proxy.enabled", state.is_some());
        let switch = read(
            machine,
            user,
            admin,
            required,
            "[features]\nnetwork_proxy=false",
        );
        inspect(&switch, "features.network_proxy", state.is_some());
    }
}

#[test]
fn provider_env_keys_are_case_sensitive_except_on_windows() {
    let user = format!(
        "{ON}[features.network_proxy.credentials.custom]\nenv=['ACCOUNT','TOKEN_CUSTOM']\nurl_prefix_from_env='SERVICE_URL'\n[shell_environment_policy.set]\nACCOUNT='original'\n"
    );
    let mut project = String::from(
        "[features.network_proxy.credentials.other]\nenv=['OTHER']\n[shell_environment_policy.set]\n",
    );
    let denied = [
        "GH_TOKEN",
        "GITHUB_TOKEN",
        "GH_ENTERPRISE_TOKEN",
        "GITHUB_ENTERPRISE_TOKEN",
        "GH_HOST",
        "OPENAI_API_KEY",
        "OPENAI_BASE_URL",
        "ACCOUNT",
        "TOKEN_CUSTOM",
        "SERVICE_URL",
        "zDoTdIr",
        "bash_env",
    ];
    for name in denied
        .into_iter()
        .chain(["OTHER", "account", "gh_host", "service_url"])
    {
        project.push_str(&format!("{name}='project'\n"));
    }
    let result = read("", &user, "", "", &project);
    for name in denied {
        check(
            &result,
            &format!("shell_environment_policy.set.{name}"),
            true,
        );
    }
    for name in ["account", "gh_host", "service_url"] {
        check(
            &result,
            &format!("shell_environment_policy.set.{name}"),
            cfg!(windows),
        );
    }
    let (row, settings) = inspect(&result, "shell_environment_policy.set.OTHER", false);
    let account = settings
        .merged
        .iter()
        .find(|m| m.key == "shell_environment_policy.set.ACCOUNT")
        .unwrap();
    assert_eq!(account.value.as_ref().unwrap().text, "original");
    assert_ne!(
        account
            .value
            .as_ref()
            .unwrap()
            .written
            .as_ref()
            .unwrap()
            .file,
        row.file
    );
    assert_eq!(account.all.len(), 1);
    assert_eq!(
        settings
            .layered
            .iter()
            .find(|l| l.file
                == account
                    .value
                    .as_ref()
                    .unwrap()
                    .written
                    .as_ref()
                    .unwrap()
                    .file)
            .unwrap()
            .source,
        Source::User
    );
    for user in ["", OFF] {
        let ordinary = read("", user, "", "", &project);
        for name in denied {
            check(
                &ordinary,
                &format!("shell_environment_policy.set.{name}"),
                false,
            );
        }
    }
}

#[test]
fn guardian_arrays_cannot_bypass_project_restrictions() {
    for key in [
        "features.guardianv3",
        "features.guardianv3.housekeeper",
        "features.guardianv3.reviewer",
    ] {
        let array = read("", "", "", "", &format!("{key}=[true]"));
        check(&array, key, true);
        let boolean = read("", "", "", "", &format!("{key}=true"));
        check(&boolean, key, false);
    }
    let named = read(
        "",
        "",
        "",
        "",
        "[features.guardianv3]\nenabled=true\nhousekeeper=[]\nreviewer=[]",
    );
    check(&named, "features.guardianv3.enabled", false);
}

struct RequiredPreference(String);

impl Preferences for RequiredPreference {
    fn read(&self, key: PreferenceKey) -> Option<PreferenceValue> {
        (key == PreferenceKey::CodexRequirements).then(|| PreferenceValue {
            forced: true,
            value: Some(STANDARD.encode(&self.0)),
        })
    }
}

#[test]
fn managed_network_switches_merge_by_layer_even_with_different_names() {
    for (lower, higher, active) in [
        (
            "[network_proxy]\nenabled=false",
            "[permissions.network]\nenabled=true",
            true,
        ),
        (
            "[permissions.network]\nenabled=true",
            "[experimental_network]\nenabled=false",
            false,
        ),
        (
            "[experimental_network]\nenabled=false",
            "[network_proxy]\nhttp_port=4000",
            false,
        ),
    ] {
        let f = Fixture::new();
        f.system("etc/codex/requirements.toml", lower);
        f.home(
            ".codex/config.toml",
            &format!(
                "{ON}[projects.\"{}\"]\ntrust_level=\"trusted\"\n",
                f.path("app").display()
            ),
        );
        f.home(
            "app/.codex/config.toml",
            "[features]\nshell_snapshot=true\nnetwork_proxy=false\n",
        );
        let result =
            scan_with_preferences(&f.roots, Arc::new(RequiredPreference(higher.to_owned())));
        check(&result, SHELL, active);
        inspect(&result, "features.network_proxy", true);
    }
}

#[test]
fn intersecting_providers_release_the_displaced_environment() {
    let result = read(
        &format!(
            "{ON}[features.network_proxy.credentials.one]\nenv=['DEMO_KEY','DEMO_OLD']\nurl_prefixes=['https://one.example.org']\nauth=['bearer']"
        ),
        "[features.network_proxy.credentials.two]\nenv=['DEMO_KEY']\nurl_prefixes=['https://two.example.org']\nauth=['bearer']",
        "",
        "",
        "[shell_environment_policy.set]\nDEMO_OLD='local'\nDEMO_KEY='ignored'",
    );
    let (_, settings) = inspect(&result, "shell_environment_policy.set.DEMO_OLD", false);
    check(&result, "shell_environment_policy.set.DEMO_KEY", true);
    assert!(
        !settings
            .merged
            .iter()
            .any(|r| r.key.contains(".credentials.one"))
    );
}
