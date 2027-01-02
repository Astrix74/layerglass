//! When plugins share a manifest or file, read order doesn't affect ownership, notices, or how
//! duplicate names are resolved for each plugin.
use super::*;

/// Both plugin manifests list `~/shared`, which contains one skill.
fn shared_folder(f: &Fixture) {
    for name in ["a", "b"] {
        let list = r#"{"entries":[{"path":"~/shared"}]}"#;
        put_plugin(f, name, "", &[("skills.json", list)]);
    }
    f.home("shared/item/SKILL.md", &named("test"));
}

/// Both plugins inherit the same manifest `list`. Only `first` contains the skill it lists.
fn shared_list(first: &str, list: &str) -> Reported {
    let f = Fixture::new();
    let inherit = r#"{"inherits":[{"path":"~/shared/other.json"}]}"#;
    let skill = named("one");
    let files = [("skills.json", inherit), ("local/SKILL.md", &skill)];
    put_plugin(&f, first, "", &files);
    put_plugin(&f, "b", "", &files[..1]);
    f.home("shared/other.json", list);
    personal(&f)
}

/// The manifest that lists the given name.
fn imported_by<'a>(c: &'a Reported, path: &str, name: &str) -> &'a str {
    let link = fact(c, path, name)
        .relations
        .iter()
        .find(|link| link.kind.key() == "Imported by")
        .unwrap();
    let file = c.files.iter().find(|file| file.id == link.file).unwrap();
    &file.path
}

/// The ID of the named item in a file.
fn id(c: &Reported, name: &str) -> String {
    let item = c.items.iter().find(|item| item.name == name);
    item.unwrap().id.clone()
}

#[test]
fn a_shared_skill_names_the_list_of_its_own_plugin() {
    let f = Fixture::new();
    shared_folder(&f);
    let c = personal(&f);
    for name in ["a", "b"] {
        assert_eq!(
            imported_by(&c, "~/shared/item/SKILL.md", &format!("{name}:test")),
            in_plugins(&format!("{name}/skills.json"))
        );
    }
}

#[test]
fn switching_off_one_plugin_keeps_the_ids_of_the_other() {
    let f = Fixture::new();
    shared_folder(&f);
    let before = id(&personal(&f), "b:test");
    put_plugin(&f, "a", r#","disabled":true"#, &[]);
    assert_eq!(id(&personal(&f), "b:test"), before);
}

#[test]
fn a_shared_list_reports_what_one_of_the_plugins_misses() {
    for first in ["a", "z"] {
        let c = shared_list(first, r#"{"entries":[{"path":"local"}]}"#);
        assert_eq!(
            state(&c, "~/shared/other.json", "entries"),
            ("Unconfirmed", "Incomplete source"),
            "{first}"
        );
        assert_eq!(
            imported_by(&c, "~/shared/other.json", "entries"),
            in_plugins("b/skills.json"),
            "{first}"
        );
    }
}

#[test]
fn a_shared_list_with_a_syntax_error_is_reported_once() {
    let c = shared_list("a", "{");
    let broken = c
        .items
        .iter()
        .filter(|item| declaration(item).reason.key() == "Malformed file");
    assert_eq!(broken.count(), 1);
}

#[test]
fn a_skill_list_may_inherit_the_agent_list() {
    let f = Fixture::new();
    put_plugin(
        &f,
        "kit",
        "",
        &[
            ("skills.json", r#"{"inherits":[{"path":"agents.json"}]}"#),
            (
                "agents.json",
                r#"{"exclude":["x"],"entries":[{"path":"tools"}]}"#,
            ),
            ("tools/one/SKILL.md", &named("one")),
            ("skills/x/SKILL.md", &named("test")),
        ],
    );
    let c = personal(&f);
    let (one, x) = (
        in_plugins("kit/tools/one/SKILL.md"),
        in_plugins("kit/skills/x/SKILL.md"),
    );
    assert_eq!(state(&c, &one, "kit:one"), ("Selected", "Declared here"));
    assert_eq!(state(&c, &x, "kit:test"), ("Disabled", "Switched off"));
}

#[test]
fn a_third_agent_of_the_same_name_makes_all_of_them_unclear() {
    for [first, second, alone] in [["a", "b", "c"], ["b", "c", "a"]] {
        let f = Fixture::new();
        let list = r#"{"entries":[{"path":"~/shared/one.md"}]}"#;
        put_plugin(&f, first, "", &[("agents.json", list)]);
        put_plugin(&f, second, "", &[("agents.json", list)]);
        put_plugin(&f, alone, "", &[("agents/solo.md", &named("test"))]);
        f.home("shared/one.md", &named("test"));
        let c = personal(&f);
        let states: Vec<_> = c
            .items
            .iter()
            .filter(|item| item.name == "test")
            .map(|item| declaration(item).state.key())
            .collect();
        assert_eq!(states, ["Unconfirmed"; 3], "{alone}");
    }
}

#[test]
fn a_lower_skill_yields_even_when_the_higher_ones_are_tied() {
    let f = Fixture::new();
    let skill = named("test");
    for dir in [
        ".gemini/antigravity-cli/skills",
        ".gemini/skills",
        ".gemini/config/skills",
    ] {
        f.home(&format!("{dir}/a/SKILL.md"), &skill);
    }
    let c = personal(&f);
    let tied = ("Unconfirmed", "Runtime required");
    assert_eq!(state(&c, "~/.gemini/skills/a/SKILL.md", "test"), tied);
    assert_eq!(
        state(&c, "~/.gemini/config/skills/a/SKILL.md", "test"),
        ("Overridden", "Higher priority")
    );
}

#[test]
fn a_file_used_as_skill_and_agent_keeps_both_details() {
    let f = Fixture::new();
    let files = [("agents/SKILL.md", &*named("test"))];
    put_plugin(&f, "kit", r#","skills":"agents""#, &files);
    let c = personal(&f);
    let path = in_plugins("kit/agents/SKILL.md");
    for name in ["kit:test", "test"] {
        let fact = fact(&c, &path, name);
        assert!(fact.folder.is_some(), "{name}");
        assert_eq!(fact.description.as_deref(), Some("example"), "{name}");
    }
}

#[test]
fn an_alias_keeps_the_name_and_the_switch_of_its_skill() {
    for (extra, expected) in [
        ("", ("Overridden", "Higher priority")),
        (r#","disabled":true"#, ("Disabled", "Switched off")),
    ] {
        let f = Fixture::new();
        put_plugin(
            &f,
            "kit",
            &format!(r#","skills":"extra"{extra}"#),
            &[
                ("extra/SKILL.md", &named("test")),
                ("skills.json", r#"{"entries":[{"path":"alias"}]}"#),
            ],
        );
        let folder = f.path(&format!("{PLUGINS}/kit"));
        f.link(&folder.join("extra"), &format!("{PLUGINS}/kit/alias"));
        let c = personal(&f);
        let alias = in_plugins("kit/alias/SKILL.md");
        assert_eq!(state(&c, &alias, "kit:test"), expected);
    }
}

#[test]
fn a_project_list_leaves_the_ids_of_personal_plugins_alone() {
    let f = Fixture::new();
    let list = r#"{"entries":[{"path":"~/shared/one.md"}]}"#;
    put_plugin(&f, "kit", "", &[("agents.json", list)]);
    f.home("shared/one.md", &named("test"));
    let before = id(&personal(&f), "test");
    f.home("repo/.agents/agents.json", list);
    let c = trusted(&f, "repo");
    let same: Vec<_> = c.items.iter().filter(|item| item.name == "test").collect();
    assert_eq!(same.len(), 2);
    let kept = same.iter().find(|item| item.id == before).unwrap();
    let list = c
        .files
        .iter()
        .find(|file| file.path == in_plugins("kit/agents.json"))
        .unwrap();
    let relations = &declaration(kept).relations;
    assert!(
        relations
            .iter()
            .any(|link| link.kind.key() == "Imported by" && link.file == list.id)
    );
}

#[test]
fn a_name_conflict_leaves_out_the_plugin_that_is_switched_off() {
    let f = Fixture::new();
    let list = r#"{"entries":[{"path":"~/shared/one.md"}]}"#;
    put_plugin(&f, "a", r#","disabled":true"#, &[("agents.json", list)]);
    put_plugin(&f, "b", "", &[("agents.json", list)]);
    f.home("shared/one.md", &named("test"));
    f.home(".gemini/config/agents/solo.md", &named("test"));
    let c = personal(&f);
    let targets: Vec<_> = fact(&c, "~/.gemini/config/agents/solo.md", "test")
        .relations
        .iter()
        .filter_map(|link| link.item.as_ref())
        .map(|id| c.items.iter().find(|item| item.id == *id).unwrap())
        .collect();
    assert_eq!(targets.len(), 1);
    assert_ne!(declaration(targets[0]).state.key(), "Disabled");
}

#[test]
fn an_alias_found_twice_is_listed_once() {
    let f = Fixture::new();
    let list = r#"{"entries":[{"path":"skills/alias"}]}"#;
    let files = [("extra/SKILL.md", &*named("test")), ("skills.json", list)];
    put_plugin(&f, "kit", r#","skills":"extra""#, &files);
    let folder = f.path(&format!("{PLUGINS}/kit/extra"));
    f.link(&folder, &format!("{PLUGINS}/kit/skills/alias"));
    let c = personal(&f);
    let alias = in_plugins("kit/skills/alias/SKILL.md");
    let file = c.files.iter().find(|file| file.path == alias).unwrap();
    assert_eq!(c.entries(file).count(), 1);
}

#[test]
fn a_project_with_the_same_list_keeps_the_ids_of_the_plugin() {
    let f = Fixture::new();
    let inherit = r#"{"inherits":[{"path":"~/shared/agents.json"}]}"#;
    let list = r#"{"entries":[{"path":"~/shared/one.md"}]}"#;
    f.home("shared/agents.json", list);
    f.home("shared/one.md", &named("test"));
    let files = [("agents.json", inherit)];
    put_plugin(&f, "kit", r#","disabled":true"#, &files);
    let alone = id(&personal(&f), "test");
    f.home("repo/.agents/agents.json", inherit);
    let c = trusted(&f, "repo");
    let found: Vec<_> = c
        .items
        .iter()
        .filter(|item| item.name == "test")
        .map(|item| (item.id == alone, declaration(item).state.key()))
        .collect();
    assert_eq!(found.len(), 2);
    assert!(found.contains(&(true, "Disabled")));
    assert!(found.contains(&(false, "Selected")));
}

#[test]
fn another_path_to_the_same_agent_yields_to_the_one_of_its_own_plugin() {
    let f = Fixture::new();
    let one = r#"{"entries":[{"path":"~/shared/one.md"}]}"#;
    let both = r#"{"entries":[{"path":"~/shared/one.md"},{"path":"~/shared/two.md"}]}"#;
    put_plugin(&f, "a", r#","disabled":true"#, &[("agents.json", one)]);
    put_plugin(&f, "b", "", &[("agents.json", both)]);
    let agent = f.home("shared/one.md", &named("test"));
    f.link(&agent, "shared/two.md");
    let c = personal(&f);
    let alias = fact(&c, "~/shared/two.md", "test");
    assert_eq!(alias.state.key(), "Overridden");
    let winner = alias.relations.iter().find_map(|link| link.item.as_ref());
    let winner = c.items.iter().find(|item| Some(&item.id) == winner);
    assert_eq!(declaration(winner.unwrap()).state.key(), "Selected");
}
