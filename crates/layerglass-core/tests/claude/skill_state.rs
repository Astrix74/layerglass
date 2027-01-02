//! Checks individual skill switches against `skills/list` in Codex 0.172, especially path
//! selectors, rule order, and scope.
#![allow(clippy::disallowed_methods)]

use crate::fixtures::Fixture;
use layerglass_core::model::{Detail, KindId, ToolId};
use layerglass_core::rules::effective_kinds;
use layerglass_core::scan;

#[test]
fn the_last_matching_personal_selector_wins_across_a_real_file_and_its_link() {
    let f = Fixture::new();
    let real = f.home(
        "shared/demo/SKILL.md",
        "---\nname: sample\ndescription: Demo\n---\n",
    );
    let alias = f.link(real.parent().unwrap(), ".agents/skills/fixture");
    let name_off = "[[skills.config]]\nname = 'sample'\nenabled = false\n";
    for path in [real, alias.join("SKILL.md")] {
        let path_on = format!(
            "[[skills.config]]\npath = {:?}\nenabled = true\n",
            path.to_str().unwrap()
        );
        for (config, expected) in [
            (format!("{name_off}{path_on}"), None),
            (format!("{path_on}{name_off}"), Some("off")),
        ] {
            f.home(".codex/config.toml", &config);
            let scanned = scan(&f.roots);
            let setup = &scanned
                .report()
                .tools
                .iter()
                .find(|t| t.id == ToolId::Codex)
                .unwrap()
                .setups[0];
            let item = &setup
                .kinds
                .iter()
                .find(|k| k.id == KindId::CodexSkills)
                .unwrap()
                .items[0];
            let Detail::Skill(skill) = &item.detail else {
                panic!("expected skill")
            };
            assert_eq!(skill.visibility.as_deref(), expected);
        }
    }
}

#[test]
fn project_skill_config_cannot_hide_a_project_skill_and_does_not_erase_the_personal_rule() {
    let f = Fixture::new();
    let project = f.path("work/demo");
    f.home(
        "work/demo/.agents/skills/tool/SKILL.md",
        "---\nname: sample\ndescription: Demo.\n---\n",
    );
    f.home(
        "work/demo/.codex/config.toml",
        "[[skills.config]]\nname = 'sample'\nenabled = false\n",
    );
    let trust = format!(
        "[projects.{:?}]\ntrust_level = 'trusted'\n",
        project.to_str().unwrap()
    );
    for expected in [None, Some("off")] {
        let mut user = trust.clone();
        if expected.is_some() {
            user += "\n[[skills.config]]\nname = 'sample'\nenabled = false\n";
            f.home(
                "work/demo/.codex/config.toml",
                "[[skills.config]]\nname = 'sample'\nenabled = true\n",
            );
        }
        f.home(".codex/config.toml", &user);
        let scanned = scan(&f.roots);
        let setup = &scanned
            .report()
            .tools
            .iter()
            .find(|t| t.id == ToolId::Codex)
            .unwrap()
            .setups[0];
        let kinds = effective_kinds(setup, &setup.projects[0]);
        let item = &kinds
            .iter()
            .find(|k| k.id == KindId::CodexSkills)
            .unwrap()
            .items[0];
        let Detail::Skill(skill) = &item.detail else {
            panic!("expected skill")
        };
        assert_eq!(skill.visibility.as_deref(), expected);
    }
}

#[test]
fn a_plugin_skills_name_and_switch_use_its_manifest_namespace() {
    let fixture = Fixture::new();
    let root = ".codex/plugins/cache/example-market/registered/1.0.0";
    fixture.home(
        &format!("{root}/.codex-plugin/plugin.json"),
        r#"{"name":"from-manifest","version":"1.0.0","skills":"./skills"}"#,
    );
    let first = fixture.home(
        &format!("{root}/skills/first/SKILL.md"),
        "---\nname: first\ndescription: One\n---\n",
    );
    fixture.home(
        &format!("{root}/skills/second/SKILL.md"),
        "---\nname: second\ndescription: Two\n---\n",
    );
    for (selector, off) in [
        ("name='first'".to_owned(), false),
        ("name='registered:first'".to_owned(), false),
        ("name='from-manifest:first'".to_owned(), true),
        (format!("path={:?}", first.to_str().unwrap()), true),
    ] {
        fixture.home(".codex/config.toml", &format!(
            "[plugins.'registered@example-market']\nenabled=true\n[[skills.config]]\n{selector}\nenabled=false\n",
        ));
        let scan = scan(&fixture.roots);
        let setup = &scan
            .report()
            .tools
            .iter()
            .find(|t| t.id == ToolId::Codex)
            .unwrap()
            .setups[0];
        let items = &setup
            .kinds
            .iter()
            .find(|k| k.id == KindId::CodexSkills)
            .unwrap()
            .items;
        assert_eq!(items.len(), 2);
        for (name, expected) in [
            ("from-manifest:first", off),
            ("from-manifest:second", false),
        ] {
            let item = items.iter().find(|i| i.name == name).unwrap();
            let Detail::Skill(skill) = &item.detail else {
                panic!("expected skill")
            };
            assert_eq!(skill.command, format!("${name}"));
            assert_eq!(skill.visibility.as_deref(), expected.then_some("off"));
            assert!(item.plugin.is_some());
        }
    }
}

#[test]
fn a_skill_reached_through_several_links_appears_once() {
    let f = Fixture::new();
    let real = f.home(
        ".agents/skills/original/SKILL.md",
        "---\nname: original\ndescription: A demonstration\n---\n",
    );
    f.link(real.parent().unwrap(), ".agents/skills/second");
    f.link(real.parent().unwrap(), ".codex/skills/third");
    f.link(real.parent().unwrap(), ".claude/skills/cross-tool");
    let scan = scan(&f.roots);
    let setup = &scan
        .report()
        .tools
        .iter()
        .find(|t| t.id == ToolId::Codex)
        .unwrap()
        .setups[0];
    assert_eq!(
        setup
            .kinds
            .iter()
            .find(|k| k.id == KindId::CodexSkills)
            .unwrap()
            .items
            .len(),
        1
    );
}
