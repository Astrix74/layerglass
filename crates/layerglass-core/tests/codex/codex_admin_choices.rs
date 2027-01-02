//! When an administrator restricts choices and providers, project settings show the value Codex
//! actually uses and link to the requirement that determines it.

use crate::fixtures::Fixture;
use layerglass_core::model::{
    ConfigIgnored, Item, KindId, MergedKey, Provider, ProviderIssue, SettingExclusion, Setup,
    ToolId,
};
use layerglass_core::{Scan, scan};

/// Scans personal configuration `user`, managed requirements `required`, and a trusted project with
/// configuration `project`.
fn scanned(user: &str, required: &str, project: &str) -> Scan {
    let f = Fixture::new();
    f.home(
        ".codex/config.toml",
        &format!(
            "{user}\n[projects.\"{}\"]\ntrust_level=\"trusted\"\n",
            f.path("work/app").display()
        ),
    );
    f.home("work/app/.codex/config.toml", project);
    f.system("etc/codex/requirements.toml", required);
    scan(&f.roots)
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

fn merged<'a>(scan: &'a Scan, key: &str) -> Option<&'a MergedKey> {
    let settings = setup(scan).projects[0].settings.as_ref().expect("settings");
    assert!(settings.unresolved.is_empty(), "{:?}", settings.unresolved);
    settings.merged.iter().find(|row| row.key == key)
}

fn text(scan: &Scan, key: &str) -> Option<String> {
    merged(scan, key).map(|row| row.value.as_ref().unwrap().text.clone())
}

/// Finds the configuration row with the given ID on either the tool or project page.
fn row<'a>(scan: &'a Scan, id: &str) -> &'a Item {
    let setup = setup(scan);
    setup
        .kinds
        .iter()
        .chain(&setup.projects[0].kinds)
        .filter(|kind| kind.id == KindId::CodexConfig)
        .flat_map(|kind| &kind.items)
        .find(|item| item.id == id)
        .expect("row")
}

/// Excluded rows and the reasons for excluding them.
fn excluded(scan: &Scan) -> Vec<(&str, ConfigIgnored)> {
    let settings = setup(scan).projects[0].settings.as_ref().expect("settings");
    settings
        .not_counted
        .iter()
        .map(|excluded| {
            let SettingExclusion::Codex { reason } = excluded.reason else {
                panic!("reason")
            };
            (row(scan, &excluded.item).name.as_str(), reason)
        })
        .collect()
}

#[test]
fn a_value_outside_the_allowed_list_falls_back_and_points_to_the_requirement() {
    let scan = scanned(
        "approval_policy=\"never\"\napprovals_reviewer=\"user\"\nsandbox_mode=\"danger-full-access\"\nweb_search=\"live\"\n",
        "allowed_approval_policies=[\"on-request\",\"untrusted\"]\nallowed_approvals_reviewers=[\"auto_review\"]\nallowed_sandbox_modes=[\"workspace-write\",\"read-only\"]\nallowed_web_search_modes=[\"indexed\",\"cached\"]\n",
        "",
    );
    for (key, value, list) in [
        ("approval_policy", "on-request", "allowed_approval_policies"),
        (
            "approvals_reviewer",
            "auto_review",
            "allowed_approvals_reviewers",
        ),
        ("sandbox_mode", "read-only", "allowed_sandbox_modes"),
        ("web_search", "cached", "allowed_web_search_modes"),
    ] {
        let merged = merged(&scan, key).expect(key);
        assert_eq!(merged.value.as_ref().unwrap().text, value, "{key}");
        assert_eq!(row(&scan, &merged.winner).name, list);
        let sources: Vec<_> = merged
            .all
            .iter()
            .map(|id| row(&scan, id).name.as_str())
            .collect();
        assert_eq!(sources, [list, key]);
    }
}

#[test]
fn an_allowed_value_stays_with_its_own_file() {
    let scan = scanned(
        "approval_policy=\"on-failure\"\napprovals_reviewer=\"guardian_subagent\"\nweb_search=\"disabled\"\n",
        "allowed_approval_policies=[\"never\",\"on-request\"]\nallowed_approvals_reviewers=[\"user\",\"auto_review\"]\nallowed_web_search_modes=[]\n",
        "",
    );
    for (key, value) in [
        ("approval_policy", "on-failure"),
        ("approvals_reviewer", "guardian_subagent"),
        ("web_search", "disabled"),
    ] {
        let merged = merged(&scan, key).expect(key);
        assert_eq!(merged.value.as_ref().unwrap().text, value);
        assert_eq!(merged.all, std::slice::from_ref(&merged.winner));
        assert_eq!(row(&scan, &merged.winner).name, key);
    }
    let closed = scanned("web_search=\"live\"\n", "allowed_web_search_modes=[]\n", "");
    assert_eq!(text(&closed, "web_search").as_deref(), Some("disabled"));
    // When the list varies by hostname, we can't tell which list applies here. Keep the value as
    // written.
    let remote = scanned(
        "sandbox_mode=\"danger-full-access\"\n",
        "allowed_sandbox_modes=[\"read-only\"]\n[[remote_sandbox_config]]\nhostname_patterns=[\"dev-*\"]\nallowed_sandbox_modes=[\"read-only\",\"danger-full-access\"]\n",
        "",
    );
    assert_eq!(
        text(&remote, "sandbox_mode").as_deref(),
        Some("danger-full-access")
    );
}

#[test]
fn granular_policies_compare_their_omitted_switches_as_off() {
    let user =
        "[approval_policy.granular]\nsandbox_approval=true\nrules=false\nmcp_elicitations=true\n";
    let same = scanned(
        user,
        "allowed_approval_policies=[\"never\",{granular={sandbox_approval=true,rules=false,mcp_elicitations=true,skill_approval=false}}]\n",
        "",
    );
    assert_ne!(text(&same, "approval_policy").as_deref(), Some("never"));
    let other = scanned(
        user,
        "allowed_approval_policies=[\"never\",{granular={sandbox_approval=true,rules=true,mcp_elicitations=true}}]\n",
        "",
    );
    assert_eq!(text(&other, "approval_policy").as_deref(), Some("never"));
}

#[test]
fn permission_profiles_use_the_managed_default_and_replace_the_sandbox_mode() {
    let user = "sandbox_mode=\"workspace-write\"\ndefault_permissions=\"mine\"\n[permissions.mine]\n[permissions.team]\n";
    let named = scanned(
        user,
        "default_permissions=\"team\"\n[allowed_permission_profiles]\nteam=true\nmine=false\n",
        "",
    );
    let default = merged(&named, "default_permissions").expect("default");
    assert_eq!(default.value.as_ref().unwrap().text, "team");
    assert!(row(&named, &default.winner).file != row(&named, &default.all[1]).file);
    assert_eq!(text(&named, "sandbox_mode"), None);
    assert_eq!(
        excluded(&named),
        [("sandbox_mode", ConfigIgnored::OtherPermissions)]
    );
    let built_in = scanned(
        user,
        "[allowed_permission_profiles]\n\":workspace\"=true\n\":read-only\"=true\n",
        "",
    );
    assert_eq!(
        text(&built_in, "default_permissions").as_deref(),
        Some(":workspace")
    );
    let allowed = scanned(
        user,
        "default_permissions=\"team\"\n[allowed_permission_profiles]\nteam=true\nmine=true\n",
        "",
    );
    assert_eq!(
        text(&allowed, "default_permissions").as_deref(),
        Some("mine")
    );
}

#[test]
fn the_highest_file_chooses_between_a_sandbox_mode_and_a_named_profile() {
    let user = "default_permissions=\":workspace\"\n";
    let project = scanned(user, "", "sandbox_mode=\"read-only\"\n");
    assert_eq!(text(&project, "sandbox_mode").as_deref(), Some("read-only"));
    assert_eq!(text(&project, "default_permissions"), None);
    assert_eq!(
        excluded(&project),
        [("default_permissions", ConfigIgnored::OtherPermissions)]
    );
    // If both forms occur in one file, select the named permission profile and ignore the legacy
    // sandbox details.
    let same = scanned(
        "sandbox_mode=\"workspace-write\"\ndefault_permissions=\":workspace\"\n[sandbox_workspace_write]\nnetwork_access=true\n",
        "",
        "",
    );
    assert_eq!(
        text(&same, "default_permissions").as_deref(),
        Some(":workspace")
    );
    assert_eq!(
        excluded(&same),
        [
            ("sandbox_mode", ConfigIgnored::OtherPermissions),
            (
                "sandbox_workspace_write.network_access",
                ConfigIgnored::OtherPermissions
            )
        ]
    );
}

#[test]
fn an_allowed_provider_uses_only_the_managed_definition() {
    let user = "openai_base_url=\"https://mine.example\"\nchatgpt_base_url=\"https://chat.example\"\n[model_providers.company]\nname=\"Mine\"\nbase_url=\"https://mine.example/v1\"\n";
    let required = "allowed_model_providers=[\"company\",\"openai\"]\n[model_providers.company]\nname=\"Company\"\nbase_url=\"https://company.example/v1\"\n";
    let first = scanned(user, required, "");
    assert!(
        matches!(&setup(&first).provider, Some(Provider::Endpoint { host }) if host == "company.example")
    );
    let choice = merged(&first, "model_provider").expect("choice");
    assert_eq!(choice.value.as_ref().unwrap().text, "company");
    assert_eq!(row(&first, &choice.winner).name, "allowed_model_providers");
    let definitions = merged(&first, "model_providers").expect("definitions");
    assert!(
        definitions
            .value
            .as_ref()
            .unwrap()
            .entries
            .iter()
            .all(|entry| entry.text != "Mine")
    );
    assert_eq!(definitions.all, std::slice::from_ref(&definitions.winner));
    let mut unused = excluded(&first);
    unused.sort_by_key(|(name, _)| *name);
    assert_eq!(
        unused,
        ["chatgpt_base_url", "model_providers", "openai_base_url"]
            .map(|name| (name, ConfigIgnored::ManagedProviders))
    );

    // A choice outside the list, an undefined ID, or an empty list prevents startup.
    for (user, required) in [
        ("model_provider=\"other\"\n", required),
        (
            "model_provider=\"team\"\n",
            "allowed_model_providers=[\"team\"]\n",
        ),
        ("", "allowed_model_providers=[]\n"),
        (
            "",
            "model_provider=\"openai\"\nallowed_model_providers=[\"company\"]\n",
        ),
    ] {
        let refused = scanned(user, required, "");
        assert_eq!(setup(&refused).provider, None, "{user}{required}");
        assert_eq!(
            setup(&refused).provider_issue,
            Some(ProviderIssue::NotAllowed)
        );
    }
}

#[test]
fn an_enrolled_gateway_answers_unless_another_allowed_provider_is_chosen() {
    let gateway = "[gateway]\nname=\"Team gateway\"\nbase_url=\"https://gateway.example\"\n";
    for user in [
        "",
        "model_provider=\"mine\"\n[model_providers.mine]\nbase_url=\"https://mine.example\"\n",
    ] {
        let scan = scanned(user, gateway, "");
        assert!(
            matches!(&setup(&scan).provider, Some(Provider::Endpoint { host }) if host == "gateway.example")
        );
        let choice = merged(&scan, "model_provider").expect("choice");
        assert_eq!(choice.value.as_ref().unwrap().text, "gateway");
        assert_eq!(row(&scan, &choice.winner).name, "gateway");
    }
    let other = scanned(
        "model_provider=\"team\"\n",
        &format!(
            "allowed_model_providers=[\"team\"]\n{gateway}[model_providers.team]\nbase_url=\"https://team.example\"\n"
        ),
        "",
    );
    assert!(
        matches!(&setup(&other).provider, Some(Provider::Endpoint { host }) if host == "team.example")
    );
}

#[test]
fn lists_codex_rejects_leave_the_effective_values_unknown() {
    for required in [
        "allowed_approval_policies=[]\n",
        "allowed_approvals_reviewers=[\"anyone\"]\n",
        "allowed_sandbox_modes=[\"workspace-write\"]\n",
        "allowed_web_search_modes=\"cached\"\n",
        "allowed_model_providers=\"openai\"\n",
        "[gateway]\nname=\"No address\"\n",
    ] {
        let scan = scanned("approval_policy=\"never\"\n", required, "");
        let settings = setup(&scan).projects[0]
            .settings
            .as_ref()
            .expect("settings");
        assert_eq!(settings.unresolved.len(), 1, "{required}");
    }
    // The new telemetry field is valid.
    let telemetry = scanned(
        "",
        "[otel]\nheaders_helper=\"print-headers\"\nheaders_helper_refresh_interval_ms=60000\n[otel.resource_attributes]\nteam=\"core\"\n",
        "",
    );
    assert!(merged(&telemetry, "otel.headers_helper").is_some());
}
