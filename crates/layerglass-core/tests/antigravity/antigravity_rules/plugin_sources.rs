//! Plugins or sources that point to the same content count separately. Within a plugin, a fixed
//! order determines which single copy to use. Expected results come from `agy plugin validate` in
//! CLI 1.6.4.
use super::*;
use layerglass_core::change_matters;

const OVERRIDDEN: (&str, &str) = ("Overridden", "Higher priority");

const OUTSIDE: (&str, &str) = ("Unconfirmed", "Outside scope");

/// The plugin's own skills and agents with their states, sorted by name.
fn stated(c: &Reported) -> Vec<(&str, &str)> {
    let mut rows: Vec<_> = c
        .items
        .iter()
        .filter(|item| {
            let fact = declaration(item);
            fact.folder.is_some() && matches!(fact.category.key(), "Skills" | "Agents")
        })
        .map(|item| (item.name.as_str(), declaration(item).state.key()))
        .collect();
    rows.sort_unstable();
    rows
}

#[test]
fn plugins_that_list_the_same_folder_each_get_its_contents() {
    let f = Fixture::new();
    let list = r#"{"entries":[{"path":"~/shared"}]}"#;
    put_plugin(&f, "a", r#","disabled":true"#, &[("skills.json", list)]);
    put_plugin(&f, "b", "", &[("skills.json", list)]);
    f.home("shared/item/SKILL.md", &named("test"));
    let c = personal(&f);
    let shared = "~/shared/item/SKILL.md";
    assert_eq!(state(&c, shared, "a:test"), ("Disabled", "Switched off"));
    assert_eq!(state(&c, shared, "b:test"), ("Selected", "Declared here"));
    assert_eq!(paths(&c).iter().filter(|path| **path == shared).count(), 1);
}

#[test]
fn a_personal_skill_listed_by_a_plugin_belongs_to_both() {
    let f = Fixture::new();
    let entry = r#"{"entries":[{"path":"~/.gemini/config/skills/item"}]}"#;
    put_plugin(&f, "kit", "", &[("skills.json", entry)]);
    f.home(".gemini/config/skills/item/SKILL.md", &named("test"));
    let c = personal(&f);
    assert_eq!(stated(&c), [("kit:test", "Selected"), ("test", "Selected")]);
}

#[test]
fn a_shared_list_applies_to_every_plugin_that_inherits_it() {
    let f = Fixture::new();
    let list = r#"{"inherits":[{"path":"~/shared/skills.json"}]}"#;
    for name in ["a", "b"] {
        let skill = named("x");
        put_plugin(
            &f,
            name,
            "",
            &[("skills.json", list), ("skills/x/SKILL.md", &skill)],
        );
    }
    f.home("shared/skills.json", r#"{"exclude":["x"]}"#);
    let c = personal(&f);
    assert_eq!(stated(&c), [("a:x", "Disabled"), ("b:x", "Disabled")]);
    let shared = c.files.iter().find(|m| m.path == "~/shared/skills.json");
    assert_eq!(c.entries(shared.unwrap()).count(), 1);
}

#[test]
fn an_inherited_list_in_a_plugin_starts_from_the_plugin_folder() {
    let f = Fixture::new();
    let (list, inherited) = (
        r#"{"inherits":[{"path":"./sub/more.json"}]}"#,
        r#"{"entries":[{"path":"./q"}]}"#,
    );
    let (root, sub) = (named("root"), named("sub"));
    put_plugin(
        &f,
        "kit",
        "",
        &[
            ("skills.json", list),
            ("sub/more.json", inherited),
            ("q/SKILL.md", &root),
            ("sub/q/SKILL.md", &sub),
        ],
    );
    assert_eq!(stated(&personal(&f)), [("kit:root", "Selected")]);
}

#[test]
fn a_file_in_another_plugin_is_registered_once() {
    let f = Fixture::new();
    let one = named("test");
    let list = r#"{"entries":[{"path":"../b/agents/one.md"}]}"#;
    put_plugin(&f, "a", "", &[("agents.json", list)]);
    put_plugin(&f, "b", "", &[("agents/one.md", &one)]);
    let c = personal(&f);
    let file = in_plugins("b/agents/one.md");
    assert_eq!(paths(&c).iter().filter(|path| **path == file).count(), 1);
    let mut ids: Vec<_> = c.items.iter().map(|item| &item.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), c.items.len());
}

#[test]
fn naming_something_in_a_default_folder_puts_it_first() {
    let f = Fixture::new();
    let same = named("same");
    let entry = |path: &str| format!(r#"{{"entries":[{{"path":"{path}"}}]}}"#);
    for (name, field) in [("file", "skills/SKILL.md"), ("folder", "skills")] {
        put_plugin(
            &f,
            name,
            &format!(r#","skills":"{field}""#),
            &[
                ("skills.json", &entry("other")),
                ("skills/SKILL.md", &same),
                ("other/SKILL.md", &same),
            ],
        );
    }
    put_plugin(
        &f,
        "listed",
        "",
        &[
            ("skills.json", &entry("skills/z")),
            ("skills/a/SKILL.md", &same),
            ("skills/z/SKILL.md", &same),
            ("agents.json", &entry("agents/z.md")),
            ("agents/a.md", &same),
            ("agents/z.md", &same),
        ],
    );
    let c = personal(&f);
    for (first, second, name) in [
        ("file/skills/SKILL.md", "file/other/SKILL.md", "file:same"),
        (
            "folder/skills/SKILL.md",
            "folder/other/SKILL.md",
            "folder:same",
        ),
        (
            "listed/skills/z/SKILL.md",
            "listed/skills/a/SKILL.md",
            "listed:same",
        ),
        ("listed/agents/z.md", "listed/agents/a.md", "same"),
    ] {
        assert_eq!(state(&c, &in_plugins(first), name).0, "Selected", "{first}");
        assert_eq!(state(&c, &in_plugins(second), name), OVERRIDDEN, "{second}");
    }
}

#[test]
fn only_the_agent_a_plugin_picks_competes_with_a_personal_one() {
    let f = Fixture::new();
    let same = named("same");
    let list = r#"{"entries":[{"path":"other.md"}]}"#;
    put_plugin(
        &f,
        "kit",
        "",
        &[
            ("agents.json", list),
            ("agents/a.md", &same),
            ("other.md", &same),
        ],
    );
    f.home(".gemini/config/agents/own.md", &same);
    let c = personal(&f);
    let other = in_plugins("kit/other.md");
    assert_eq!(
        result(&c, &in_plugins("kit/agents/a.md"), "same"),
        ("Overridden", "Higher priority", Some(other.as_str()))
    );
    let unsettled = ("Unconfirmed", "Runtime required");
    assert_eq!(state(&c, &other, "same"), unsettled);
    assert_eq!(
        state(&c, "~/.gemini/config/agents/own.md", "same"),
        unsettled
    );
}

#[test]
fn a_named_skill_file_that_is_gone_does_not_open_its_folder() {
    let f = Fixture::new();
    let child = named("child");
    let field = r#","skills":"one/SKILL.md""#;
    put_plugin(&f, "kit", field, &[("one/child/SKILL.md", &child)]);
    assert!(stated(&personal(&f)).is_empty());
}

#[test]
fn version_folders_listed_directly_are_plain_skills() {
    let f = Fixture::new();
    let list = r#"{"entries":[{"path":"more/pack"}]}"#;
    let (one, two) = (named("one"), named("two"));
    put_plugin(
        &f,
        "kit",
        "",
        &[
            ("skills.json", list),
            ("more/pack/1.0.0/SKILL.md", &one),
            ("more/pack/2.0.0/SKILL.md", &two),
        ],
    );
    assert_eq!(
        stated(&personal(&f)),
        [("kit:one", "Selected"), ("kit:two", "Selected")]
    );
}

#[test]
fn a_disabled_plugin_never_competes() {
    let f = Fixture::new();
    let list = r#"{"entries":[{"path":"bad"}]}"#;
    put_plugin(
        &f,
        "kit",
        r#","disabled":true"#,
        &[
            ("skills.json", list),
            ("bad/SKILL.md", "---\nname: test\n---\nbody"),
        ],
    );
    f.home(".gemini/config/skills/item/SKILL.md", &named("kit:test"));
    let c = personal(&f);
    assert_eq!(
        state(&c, &in_plugins("kit/bad/SKILL.md"), "kit:test"),
        ("Disabled", "Switched off")
    );
    assert_eq!(
        state(&c, "~/.gemini/config/skills/item/SKILL.md", "kit:test"),
        ("Selected", "Declared here")
    );
}

#[test]
fn a_linked_folder_in_a_plugin_counts_once() {
    let f = Fixture::new();
    let text = "---\ndescription: x\n---\nbody";
    let list = r#"{"entries":[{"path":"alias"}]}"#;
    let field = r#","skills":"extra/SKILL.md""#;
    put_plugin(
        &f,
        "kit",
        field,
        &[("skills.json", list), ("extra/SKILL.md", text)],
    );
    let folder = f.path(&format!("{PLUGINS}/kit"));
    f.link(&folder.join("extra"), &format!("{PLUGINS}/kit/alias"));
    let c = personal(&f);
    let kept = in_plugins("kit/extra/SKILL.md");
    assert_eq!(state(&c, &kept, "kit:extra").0, "Selected");
    assert_eq!(
        result(&c, &in_plugins("kit/alias/SKILL.md"), "kit:alias"),
        ("Overridden", "Higher priority", Some(kept.as_str()))
    );
    let entry = |name: &str| c.items.iter().find(|item| item.name == name).unwrap();
    let (kept, alias) = (entry("kit:extra"), entry("kit:alias"));
    for (from, to) in [(alias, kept), (kept, alias)] {
        let mut links = declaration(from).relations.iter();
        assert!(links.any(|link| link.item.as_ref() == Some(&to.id)));
    }
}

#[test]
fn lists_in_plugins_with_one_name_are_as_unsettled_as_the_plugins() {
    let f = Fixture::new();
    let list = r#"{"entries":[{"path":"one"}]}"#;
    for folder in ["a", "b"] {
        f.home(
            &format!("{PLUGINS}/{folder}/plugin.json"),
            r#"{"name":"kit"}"#,
        );
        f.home(&format!("{PLUGINS}/{folder}/skills.json"), list);
        f.home(&format!("{PLUGINS}/{folder}/one/SKILL.md"), &named(folder));
    }
    let c = personal(&f);
    for folder in ["a", "b"] {
        assert_eq!(
            state(&c, &in_plugins(&format!("{folder}/skills.json")), "entries"),
            ("Unconfirmed", "Runtime required")
        );
    }
}

#[test]
fn a_list_cannot_open_the_whole_home_folder() {
    let f = Fixture::new();
    let list = r#"{"entries":[{"path":"~"}]}"#;
    f.home("sample.md", "---\ntrigger: always_on\n---\nbody");
    f.home("repo/.agents/plugins/kit/plugin.json", r#"{"name":"kit"}"#);
    f.home("repo/.agents/plugins/kit/rules.json", list);
    f.home("repo/.agents/rules.json", list);
    f.home(".gemini/config/rules.json", list);
    let c = opened(&f, "repo");
    assert!(!paths(&c).contains(&"~/sample.md"), "{:?}", paths(&c));
    for file in [
        "~/repo/.agents/plugins/kit/rules.json",
        "~/repo/.agents/rules.json",
        "~/.gemini/config/rules.json",
    ] {
        assert_eq!(state(&c, file, "entries"), OUTSIDE, "{file}");
    }
}

#[test]
fn a_listed_path_that_does_not_exist_yet_is_watched_by_name() {
    let f = Fixture::new();
    f.home(
        ".gemini/config/skills.json",
        r#"{"entries":[{"path":"~/sample"}]}"#,
    );
    let list = r#"{"entries":[{"path":"~/helper.md"}]}"#;
    put_plugin(&f, "kit", "", &[("agents.json", list)]);
    let c = personal(&f);
    let watched = c.scan.watch_paths();
    for place in ["sample", "helper.md"] {
        assert!(change_matters(&watched, &f.path(place)), "{place}");
    }
    assert!(!change_matters(&watched, &f.path("other.md")));
}
