//! Permission profiles selected by name and instruction files referenced by path must exist.
use super::*;
use layerglass_core::model::{Expected, ReferenceProblem};

/// A fixture with the verified version installed and `config` as the personal configuration.
fn with(config: &str) -> Fixture {
    let f = Fixture::new();
    f.system("opt/homebrew/Caskroom/codex/0.180.0/codex", "");
    f.home(".codex/config.toml", config);
    f
}

/// Issues on the tool page, with each line and the names allowed there.
fn undefined(config: &str) -> Vec<(u32, Vec<Expected>)> {
    on_the_tool_page(&scan(&with(config).roots))
        .into_iter()
        .map(|(reason, line, _)| match reason {
            DiagnosticReason::RefusedValue { expected, .. } => (line, expected),
            other => panic!("{other:?}"),
        })
        .collect()
}

fn names(names: &[&str]) -> Vec<Expected> {
    let word = |text: &&str| Expected::Word {
        text: (*text).to_owned(),
    };
    names.iter().map(word).collect()
}

const DEV: &str = "[permissions.dev]\ndescription = 'Development'\n";

#[test]
fn a_selected_permission_profile_must_be_defined() {
    let built_in = [":read-only", ":workspace", ":danger-full-access"];
    let with_dev = names(&[&built_in[..], &["dev"]].concat());
    for (config, expected) in [
        (
            "default_permissions = 'dev'\n".into(),
            vec![(1, names(&built_in))],
        ),
        (
            "default_permissions = ':nope'\n".into(),
            vec![(1, names(&built_in))],
        ),
        (
            format!("default_permissions = ''\n{DEV}"),
            vec![(1, with_dev.clone())],
        ),
        (
            format!("default_permissions = 'other'\n{DEV}"),
            vec![(1, with_dev)],
        ),
        ("default_permissions = ':workspace'\n".into(), vec![]),
        (format!("default_permissions = 'dev'\n{DEV}"), vec![]),
        (
            format!("default_permissions = 'dev'\n{DEV}extends = ':workspace'\n"),
            vec![],
        ),
        (
            format!("default_permissions = 'dev'\n{DEV}extends = ':danger-full-access'\n"),
            vec![(4, names(&built_in[..2]))],
        ),
        (
            format!("default_permissions = 'dev'\n{DEV}extends = 'dev'\n"),
            vec![(4, names(&built_in[..2]))],
        ),
        // An error in an unselected profile doesn't affect startup.
        (
            format!("default_permissions = ':workspace'\n{DEV}extends = 'nope'\n"),
            vec![],
        ),
        // With `sandbox_mode` set and no `default_permissions`, the `dev` profile in this file is
        // ignored.
        (format!("sandbox_mode = 'read-only'\n{DEV}"), vec![]),
        (
            "sandbox_mode = 'read-only'\ndefault_permissions = 'nope'\n".into(),
            vec![(2, names(&built_in))],
        ),
        ("[permissions]\n".into(), vec![]),
        (
            DEV.into(),
            vec![(
                1,
                vec![Expected::Field {
                    name: "default_permissions".into(),
                }],
            )],
        ),
    ] {
        assert_eq!(undefined(&config), expected, "{config}");
    }
}

#[test]
fn managed_permissions_and_unverified_versions_are_left_open() {
    let f = with("default_permissions = 'nope'\n");
    f.system(
        "etc/codex/requirements.toml",
        "[allowed_permission_profiles]\n':workspace' = true\n':read-only' = true\n",
    );
    assert_eq!(on_the_tool_page(&scan(&f.roots)), []);
    let f = with("default_permissions = 'nope'\n");
    f.system("opt/homebrew/Caskroom/codex/0.181.0/codex", "");
    assert_eq!(on_the_tool_page(&scan(&f.roots)), []);
}

#[test]
fn an_instruction_file_must_exist() {
    let missing = DiagnosticReason::Reference {
        problem: ReferenceProblem::Missing,
    };
    for key in [
        "model_instructions_file",
        "experimental_compact_prompt_file",
        "model_catalog_json",
    ] {
        let f = with(&format!("model = 'x'\n{key} = 'notes.txt'\n"));
        assert_eq!(
            on_the_tool_page(&scan(&f.roots)),
            [(missing.clone(), 2, key.to_owned())]
        );
        f.home(".codex/notes.txt", "Instructions");
        assert_eq!(on_the_tool_page(&scan(&f.roots)), [], "{key}");
    }
}

#[test]
fn a_project_replaces_the_choice_of_the_personal_configuration() {
    let project = |personal: &str, own: &str| {
        let f = with("");
        let trusted = format!(
            "[projects.\"{}\"]\ntrust_level = 'trusted'\n",
            f.path("project").display()
        );
        f.home(".codex/config.toml", &format!("{personal}\n{trusted}"));
        f.home("project/.codex/config.toml", own);
        in_the_project(&scan(&f.roots)).len()
    };
    for (personal, own, problems) in [
        (
            "default_permissions = 'nope'",
            "sandbox_mode = 'read-only'\n",
            0,
        ),
        (DEV, "default_permissions = 'dev'\n", 0),
        (DEV, "sandbox_mode = 'read-only'\n", 0),
        ("model_instructions_file = 'nope.md'", "model = 'x'\n", 1),
        ("model = 'x'", "model_instructions_file = 'nope.md'\n", 1),
        (
            "model_instructions_file = 'nope.md'",
            "model_instructions_file = 'config.toml'\n",
            0,
        ),
    ] {
        assert_eq!(project(personal, own), problems, "{personal} + {own}");
    }
}
