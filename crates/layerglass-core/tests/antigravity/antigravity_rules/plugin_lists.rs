//! Tests skill locations inside plugins and the manifest at the plugin root. Expected results come
//! from `agy plugin validate` in CLI 1.6.4.
use super::*;

/// The directory of the plugin under test.
const KIT: &str = ".gemini/config/plugins/kit";

/// A rule that always takes effect.
const RULE: &str = "---\ntrigger: always_on\n---\nbody";

/// Writes the plugin manifest and returns its path.
fn manifest(f: &Fixture, text: &str) -> String {
    f.home(&format!("{KIT}/plugin.json"), text);
    format!("~/{KIT}/plugin.json")
}

/// Writes a skill or agent in the plugin.
fn add(f: &Fixture, place: &str, name: &str) {
    f.home(&format!("{KIT}/{place}"), &named(name));
}

/// Skill files read from the plugin, relative to its directory.
fn skills(c: &Reported) -> Vec<&str> {
    let mut found: Vec<_> = paths(c)
        .into_iter()
        .filter_map(|path| {
            path.strip_prefix("~/")?
                .strip_prefix(KIT)?
                .strip_prefix('/')
        })
        .filter(|path| path.ends_with("SKILL.md"))
        .collect();
    found.sort_unstable();
    found
}

#[test]
fn a_plugin_skill_can_sit_directly_in_the_skills_folder() {
    let f = Fixture::new();
    let parent = manifest(&f, r#"{"name":"kit"}"#);
    f.home(
        &format!("{KIT}/skills/SKILL.md"),
        "---\ndescription: x\n---\n",
    );
    add(&f, "skills/lint/SKILL.md", "lint");
    // Neither deeper directories nor versioned skill packages load.
    add(&f, "skills/group/inner/SKILL.md", "inner");
    add(&f, "skills/pack/1.0.0/SKILL.md", "pack");
    let c = personal(&f);
    assert_eq!(skills(&c), ["skills/SKILL.md", "skills/lint/SKILL.md"]);
    assert_eq!(
        result(&c, &format!("~/{KIT}/skills/SKILL.md"), "kit:skills"),
        ("Selected", "Declared here", Some(parent.as_str()))
    );
}

#[test]
fn a_manifest_names_a_skill_file_a_skill_folder_or_a_folder_of_them() {
    let f = Fixture::new();
    manifest(
        &f,
        r#"{"name":"kit","skills":["./one/SKILL.md","two","three","four/guide.md",".","skills/pack/1.0.0"]}"#,
    );
    for place in [
        "one/SKILL.md",
        "one/inner/SKILL.md",
        "two/SKILL.md",
        "two/inner/SKILL.md",
        "three/a/SKILL.md",
        "three/b/SKILL.md",
        "four/guide.md",
        "SKILL.md",
        "skills/pack/1.0.0/SKILL.md",
        "skills/pack/2.0.0/SKILL.md",
    ] {
        add(&f, place, &place.replace('/', "-"));
    }
    assert_eq!(
        skills(&personal(&f)),
        [
            "SKILL.md",
            "one/SKILL.md",
            "skills/pack/1.0.0/SKILL.md",
            "three/a/SKILL.md",
            "three/b/SKILL.md",
            "two/SKILL.md",
        ]
    );
}

#[test]
fn lists_in_a_plugin_add_and_exclude_only_its_own_contents() {
    let f = Fixture::new();
    for schema in [
        "",
        r#","$schema":"https://agent-plugins.org/schemas/1.0.0/plugin.schema.json""#,
    ] {
        manifest(&f, &format!(r#"{{"name":"kit"{schema}}}"#));
        for (list, folder) in [
            ("skills.json", "more"),
            ("rules.json", "guides"),
            ("agents.json", "helpers"),
        ] {
            f.home(
                &format!("{KIT}/{list}"),
                &format!(r#"{{"entries":[{{"path":"./{folder}"}}],"exclude":["off"]}}"#),
            );
        }
        for skill in ["skills/on", "skills/off", "more/extra"] {
            add(&f, &format!("{skill}/SKILL.md"), skill);
        }
        add(&f, "more/pack/1.0.0/SKILL.md", "pack");
        add(&f, "agents/off.md", "first");
        add(&f, "helpers/second.md", "second");
        f.home(&format!("{KIT}/rules/off.md"), RULE);
        f.home(&format!("{KIT}/guides/style.md"), RULE);
        f.home(".gemini/config/skills/off/SKILL.md", &named("own"));
        let c = personal(&f);
        let of = |place: &str, name: &str| result(&c, &format!("~/{KIT}/{place}"), name);
        let list = |name: &str| format!("~/{KIT}/{name}");
        let (skill, rule, agent) = (list("skills.json"), list("rules.json"), list("agents.json"));
        for (place, name, from) in [
            ("more/extra/SKILL.md", "kit:more/extra", &skill),
            ("guides/style.md", "style.md", &rule),
            ("helpers/second.md", "second", &agent),
        ] {
            assert_eq!(of(place, name).0, "Selected", "{place}");
            assert_eq!(state(&c, from, "entries").0, "Selected");
        }
        for (place, name, from) in [
            ("skills/off/SKILL.md", "kit:skills/off", &skill),
            ("rules/off.md", "off.md", &rule),
            ("agents/off.md", "first", &agent),
        ] {
            assert_eq!(
                of(place, name),
                ("Disabled", "Switched off", Some(from.as_str())),
                "{place}"
            );
        }
        assert_eq!(of("skills/on/SKILL.md", "kit:skills/on").0, "Selected");
        assert_eq!(
            skills(&c),
            [
                "more/extra/SKILL.md",
                "skills/off/SKILL.md",
                "skills/on/SKILL.md"
            ]
        );
        assert_eq!(
            result(&c, "~/.gemini/config/skills/off/SKILL.md", "own"),
            HERE
        );
    }
}

#[test]
fn a_plugin_keeps_the_first_of_its_skills_or_agents_with_one_name() {
    let f = Fixture::new();
    manifest(&f, r#"{"name":"kit","skills":["./named"]}"#);
    f.home(
        &format!("{KIT}/skills.json"),
        r#"{"entries":[{"path":"./listed"}]}"#,
    );
    f.home(
        &format!("{KIT}/agents.json"),
        r#"{"entries":[{"path":"./helpers"}]}"#,
    );
    for place in ["named/z", "listed/y", "skills/a", "skills/b"] {
        add(&f, &format!("{place}/SKILL.md"), "same");
    }
    add(&f, "helpers/z.md", "audit");
    add(&f, "agents/a.md", "audit");
    let c = personal(&f);
    let first = format!("~/{KIT}/named/z/SKILL.md");
    assert_eq!(state(&c, &first, "kit:same"), ("Selected", "Declared here"));
    for place in ["listed/y", "skills/a", "skills/b"] {
        assert_eq!(
            result(&c, &format!("~/{KIT}/{place}/SKILL.md"), "kit:same"),
            ("Overridden", "Higher priority", Some(first.as_str())),
            "{place}"
        );
    }
    let first = format!("~/{KIT}/helpers/z.md");
    assert_eq!(state(&c, &first, "audit"), ("Selected", "Declared here"));
    assert_eq!(
        result(&c, &format!("~/{KIT}/agents/a.md"), "audit"),
        ("Overridden", "Higher priority", Some(first.as_str()))
    );
}

#[test]
fn a_list_in_a_disabled_plugin_does_nothing() {
    let f = Fixture::new();
    let parent = manifest(&f, r#"{"name":"kit","disabled":true}"#);
    f.home(
        &format!("{KIT}/skills.json"),
        r#"{"entries":[{"path":"./more"}]}"#,
    );
    add(&f, "more/extra/SKILL.md", "extra");
    let c = personal(&f);
    let off = ("Disabled", "Switched off", Some(parent.as_str()));
    assert_eq!(result(&c, &format!("~/{KIT}/skills.json"), "entries"), off);
    assert_eq!(
        result(&c, &format!("~/{KIT}/more/extra/SKILL.md"), "kit:extra"),
        off
    );
}
