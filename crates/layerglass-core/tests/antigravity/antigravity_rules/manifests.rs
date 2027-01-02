//! What manifests include and exclude.
use super::*;
use layerglass_core::model::declaration::Content;

/// The project's skill manifest.
const LIST: &str = "~/repo/.agents/skills.json";

#[test]
fn an_inherited_list_is_narrowed_and_keeps_its_own_base() {
    let f = Fixture::new();
    f.home(
        "repo/.agents/skills.json",
        r#"{"inherits":[{"path":"team/.agents/skills.json","exclude":["ignored"]}]}"#,
    );
    f.home(
        "repo/team/.agents/skills.json",
        r#"{"entries":[{"path":"tools","include_only":["database/migrate","ignored"]}]}"#,
    );
    f.home(
        "repo/team/tools/database/migrate/SKILL.md",
        &named("migrate"),
    );
    f.home("repo/team/tools/ignored/SKILL.md", &named("ignored"));
    f.home("repo/team/tools/other/SKILL.md", &named("other"));
    let c = trusted(&f, "repo");
    assert!(!c.incomplete);
    let team = "~/repo/team/.agents/skills.json";
    let skill = "~/repo/team/tools/database/migrate/SKILL.md";
    assert_eq!(
        result(&c, LIST, "inherits"),
        ("Selected", "Manifest filter", Some(team))
    );
    assert_eq!(
        result(&c, skill, "migrate"),
        ("Selected", "Declared here", Some(team))
    );
    assert_eq!(paths(&c)[1..], [LIST, team, skill]);
    assert_eq!(fact(&c, team, "entries").value.as_deref(), Some("tools"));
}

#[test]
fn names_are_compared_literally() {
    let f = Fixture::new();
    f.home(
        "repo/.agents/skills.json",
        r#"{"entries":[{"path":"tools","include_only":["team","load-*"]},{"path":"other","exclude":false}]}"#,
    );
    for name in [
        "tools/team",
        "tools/team.other",
        "tools/load-test",
        "other/load-test",
    ] {
        let last = name.rsplit('/').next().unwrap();
        f.home(&format!("repo/{name}/SKILL.md"), &named(last));
    }
    let c = trusted(&f, "repo");
    assert_eq!(paths(&c)[1..], [LIST, "~/repo/tools/team/SKILL.md"]);
    let states: Vec<_> = c
        .items
        .iter()
        .filter(|item| item.name == "entries")
        .map(|item| declaration(item).state.key())
        .collect();
    assert_eq!(states, ["Selected", "Invalid"]);
}

#[test]
fn an_exclusion_hides_every_source_except_the_cli_folders() {
    let f = Fixture::new();
    for dir in [
        ".gemini/config/skills",
        ".agents/skills",
        "repo/.agents/skills",
    ] {
        f.home(&format!("{dir}/demo/SKILL.md"), &named("demo"));
    }
    f.home(".gemini/skills/demo/SKILL.md", &named("demo"));
    f.home("repo/.agents/skills.json", r#"{"exclude":["demo"]}"#);
    let c = trusted(&f, "repo");
    for dir in [
        ".gemini/config/skills",
        ".agents/skills",
        "repo/.agents/skills",
    ] {
        assert_eq!(
            result(&c, &format!("~/{dir}/demo/SKILL.md"), "demo"),
            ("Disabled", "Switched off", Some(LIST)),
            "{dir}"
        );
    }
    assert_eq!(result(&c, "~/.gemini/skills/demo/SKILL.md", "demo"), HERE);
}

#[test]
fn lists_in_a_parent_folder_use_that_folder_first() {
    let f = Fixture::new();
    f.home("repo/.git/HEAD", "");
    f.home(
        "repo/.agents/skills.json",
        r#"{"entries":[{"path":"tools"}]}"#,
    );
    f.home(
        "repo/app/.agents/skills.json",
        r#"{"entries":[{"path":"local"},{"path":"more"}]}"#,
    );
    for (dir, name) in [("tools", "one"), ("app/local", "two"), ("more", "three")] {
        f.home(&format!("repo/{dir}/{name}/SKILL.md"), &named(name));
    }
    let c = trusted(&f, "repo/app");
    assert!(!c.incomplete);
    for (dir, name) in [("tools", "one"), ("app/local", "two"), ("more", "three")] {
        let path = format!("~/repo/{dir}/{name}/SKILL.md");
        assert_eq!(fact(&c, &path, name).state.key(), "Selected", "{dir}");
    }
}

#[test]
fn a_listed_folder_may_be_inside_a_linked_one() {
    let f = Fixture::new();
    f.home("repo/shared/tools/lint/SKILL.md", &named("lint"));
    f.link(&f.path("repo/shared"), "repo/linked");
    f.home(
        "repo/.agents/skills.json",
        r#"{"entries":[{"path":"linked/tools"}]}"#,
    );
    let c = trusted(&f, "repo");
    assert!(!c.incomplete);
    assert_eq!(
        result(&c, "~/repo/linked/tools/lint/SKILL.md", "lint"),
        ("Selected", "Declared here", Some(LIST))
    );
}

#[test]
fn a_list_cannot_reach_unapproved_folders() {
    let f = Fixture::new();
    f.home("secret/a/SKILL.md", &named("a"));
    f.home("secret/skills.json", "{}");
    f.link(&f.path("secret"), "repo/redirected");
    f.home(
        "repo/.agents/skills.json",
        r#"{"inherits":[{"path":".agents/skills.json"},{"path":"../secret/skills.json"}],
            "entries":[{"path":"redirected"},{"path":"~/secret"},{"path":"missing"}]}"#,
    );
    let c = trusted(&f, "repo");
    assert!(c.incomplete);
    assert_eq!(paths(&c)[1..], [LIST]);
    let found: Vec<_> = c
        .items
        .iter()
        .filter(|item| matches!(item.name.as_str(), "entries" | "inherits"))
        .map(|item| {
            let fact = declaration(item);
            (
                fact.value.as_deref().unwrap(),
                fact.state.key(),
                fact.reason.key(),
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            ("redirected", "Unconfirmed", "Outside scope"),
            ("~/secret", "Unconfirmed", "Outside scope"),
            ("missing", "Unconfirmed", "Incomplete source"),
            // The manifest references itself.
            (".agents/skills.json", "Invalid", "Invalid declaration"),
            ("../secret/skills.json", "Unconfirmed", "Outside scope"),
        ]
    );
}

#[test]
fn personal_lists_can_name_any_folder_at_home() {
    let f = Fixture::new();
    f.home("shared/rules/style.md", "---\ntrigger: always_on\n---\n");
    f.home("shared/audit.md", &named("audit"));
    f.home("credentials/a.md", "---\ntrigger: always_on\n---\n");
    f.home(
        ".gemini/config/rules.json",
        r#"{"entries":[{"path":"~/shared/rules"},{"path":"~/credentials"}],"inherits":[{"path":"rules.json"}]}"#,
    );
    f.home(
        ".gemini/config/agents.json",
        r#"{"entries":[{"path":"~/shared/audit.md"}]}"#,
    );
    let c = personal(&f);
    let rules = "~/.gemini/config/rules.json";
    let agents = "~/.gemini/config/agents.json";
    assert_eq!(
        result(&c, "~/shared/rules/style.md", "style.md"),
        ("Selected", "Declared here", Some(rules))
    );
    assert_eq!(
        result(&c, "~/shared/audit.md", "audit"),
        ("Selected", "Declared here", Some(agents))
    );
    assert!(!paths(&c).iter().any(|path| path.contains("credentials")));
    // A personal manifest can't use a relative path to reference another manifest.
    assert_eq!(
        state(&c, rules, "inherits"),
        ("Invalid", "Invalid declaration")
    );
}

#[test]
fn only_manifest_rows_without_content_keep_the_path_for_the_list() {
    let f = Fixture::new();
    for name in ["agents", "plugins", "skills", "rules", "workflows"] {
        f.home(
            &format!("repo/.agents/{name}.json"),
            r#"{"entries":[{"path":"tools"}],"inherits":[{"path":"other.json"}]}"#,
        );
    }
    let c = trusted(&f, "repo");
    for name in ["agents", "plugins", "skills", "rules", "workflows"] {
        for (key, path) in [("entries", "tools"), ("inherits", "other.json")] {
            let row = fact(&c, &format!("~/repo/.agents/{name}.json"), key);
            if matches!(name, "rules" | "workflows") {
                let Some(Content::Value(value)) = &row.content else {
                    panic!("{name}")
                };
                assert_eq!(value.entries[0].text, path);
                assert!(row.value.is_none(), "{name}");
            } else {
                assert!(row.content.is_none());
                assert_eq!(row.value.as_deref(), Some(path), "{name}");
            }
        }
    }
}

#[test]
fn personal_directory_uses_the_setting_value() {
    let f = Fixture::new();
    f.home(
        "repo/.gemini/config.json",
        r#"{"personal_customization_dir":"people/{user}"}"#,
    );
    let c = trusted(&f, "repo");
    let row = fact(
        &c,
        "~/repo/.gemini/config.json",
        "personal_customization_dir",
    );
    let Some(Content::Setting(setting)) = &row.content else {
        panic!()
    };
    assert_eq!(setting.value.text, "people/{user}");
    assert!(row.value.is_none());
}
