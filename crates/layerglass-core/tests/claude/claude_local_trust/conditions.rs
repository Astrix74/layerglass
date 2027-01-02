// Local settings in the configuration home take effect immediately. Settings moved to the
// repository root still follow the project's own trust rules.

use super::*;

#[test]
fn configuration_home_exception_only_applies_to_its_own_local_file() {
    for moved in [false, true] {
        let fx = Fixture::new();
        fx.home("repo/.git/config", "");
        fx.home(".claude/settings.json", "{}");
        let home = fx.path("repo/config-home/.claude");
        let dir = fx.path("repo/config-home");
        fx.home(
            ".zshrc",
            &format!("export CLAUDE_CONFIG_DIR=\"{}\"\n", home.display()),
        );
        fx.home("repo/config-home/.claude/settings.json", "{}");
        fx.home("repo/config-home/.claude/.claude.json", &serde_json::json!({"projects":{
            dir.display().to_string(): {"hasTrustDialogAccepted":false,"lastSessionId":"fixture"}
        }}).to_string());
        fx.home(
            if moved {
                "repo/.claude/settings.local.json"
            } else {
                "repo/config-home/.claude/settings.local.json"
            },
            r#"{"permissions":{"allow":["Read"]}}"#,
        );
        let scan = scan(&fx.roots);
        let here = scan.report().tools[0]
            .setups
            .iter()
            .flat_map(|setup| &setup.projects)
            .find(|project| project.name == "config-home")
            .unwrap();
        assert_eq!(
            setting(here, "permissions.allow").trust,
            if moved {
                SettingTrust::Required
            } else {
                SettingTrust::Satisfied
            }
        );
    }
}
