//! Skills.
use super::*;

fn at(dir: &str) -> String {
    format!("~/{dir}/demo/SKILL.md")
}

#[test]
fn closer_sources_replace_skills_with_the_same_name() {
    let f = Fixture::new();
    // From lowest to highest priority.
    let sources = [
        "extra",
        ".openclaw/skills",
        ".agents/skills",
        ".openclaw/workspace/.agents/skills",
        ".openclaw/workspace/skills",
    ];
    for dir in sources {
        f.home(&format!("{dir}/demo/SKILL.md"), &named("demo"));
    }
    let c = with_config(&f, "{skills:{load:{extraDirs:['~/extra']}}}");
    let top = at(sources[4]);
    assert_eq!(fact(&c, &top, "demo").state.key(), "Selected");
    for dir in &sources[..4] {
        assert_eq!(
            result(&c, &at(dir), "demo"),
            ("Overridden", "Higher priority", Some(top.as_str())),
            "{dir}"
        );
    }
    assert_eq!(result(&c, CONFIG, "skills.load.extraDirs"), HERE);
}

#[test]
fn a_disabled_skill_still_hides_the_lower_one() {
    let f = Fixture::new();
    f.home(".openclaw/skills/demo/SKILL.md", &named("demo"));
    f.home(".openclaw/workspace/skills/demo/SKILL.md", &named("demo"));
    let c = with_config(
        &f,
        "{skills:{entries:{demo:{enabled:false},weather:{enabled:false},notes:{}}}}",
    );
    let own = at(".openclaw/workspace/skills");
    assert_eq!(
        result(&c, &own, "demo"),
        ("Disabled", "Switched off", Some(CONFIG))
    );
    assert_eq!(
        fact(&c, &at(".openclaw/skills"), "demo").state.key(),
        "Overridden"
    );
    // A switch without a matching file belongs to a bundled skill. Keep its explanation in the
    // configuration.
    assert_eq!(result(&c, CONFIG, "skills.entries.weather"), HERE);
    assert_eq!(result(&c, CONFIG, "skills.entries.notes"), HERE);
}

#[test]
fn agents_with_their_own_copy_leave_the_shared_one_open() {
    let f = Fixture::new();
    f.home(".openclaw/skills/demo/SKILL.md", &named("demo"));
    for dir in ["a/skills", "b/.agents/skills"] {
        f.home(&format!(".openclaw/{dir}/same/SKILL.md"), &named("same"));
    }
    f.home(".openclaw/a/skills/demo/SKILL.md", &named("demo"));
    let c = with_config(
        &f,
        "{agents:{ownership:'explicit',entries:{\
          a:{workspace:'~/.openclaw/a'},b:{workspace:'~/.openclaw/b'}}}}",
    );
    // Agent b uses the shared copy and agent a uses its own.
    let own = at(".openclaw/a/skills");
    assert_eq!(
        result(&c, &at(".openclaw/skills"), "demo"),
        ("Unconfirmed", "Runtime required", Some(own.as_str()))
    );
    assert_eq!(fact(&c, &own, "demo").state.key(), "Selected");
    // Skills with the same name in different workspaces don't affect each other.
    for path in [
        "~/.openclaw/a/skills/same/SKILL.md",
        "~/.openclaw/b/.agents/skills/same/SKILL.md",
    ] {
        assert_eq!(result(&c, path, "same"), HERE);
    }
}

#[test]
fn an_agent_list_limits_skills_by_name() {
    let f = Fixture::new();
    for name in ["demo", "other"] {
        f.home(&format!(".openclaw/skills/{name}/SKILL.md"), &named(name));
    }
    let c = with_config(&f, "{agents:{defaults:{skills:['demo']}}}");
    assert_eq!(result(&c, &at(".openclaw/skills"), "demo"), HERE);
    let other = "~/.openclaw/skills/other/SKILL.md";
    assert_eq!(
        result(&c, other, "other"),
        ("Disabled", "Switched off", Some(CONFIG))
    );
    // An agent's own list replaces the entire default list. The other agent can still use the
    // skill.
    let c = with_config(
        &f,
        "{agents:{ownership:'explicit',defaults:{skills:['demo']},entries:{a:{skills:['other']},b:{}}}}",
    );
    assert_eq!(result(&c, other, "other"), HERE);
    assert_eq!(result(&c, &at(".openclaw/skills"), "demo"), HERE);
}

#[test]
fn a_skill_needs_a_readable_header_and_a_description() {
    let f = Fixture::new();
    for (name, text) in [
        ("none", "body"),
        ("undescribed", "---\nname: undescribed\n---\n"),
        ("unclosed", "---\nname: unclosed\ndescription: x\n"),
        ("broken", "---\nname: [\ndescription: x\n---\n"),
        // The description contains an unquoted colon. Try reading it again as plain text.
        ("prose", "---\ndescription: Use when: asked\n---\n"),
    ] {
        f.home(&format!(".openclaw/skills/{name}/SKILL.md"), text);
    }
    let c = with_config(&f, "{}");
    for name in ["none", "undescribed", "unclosed", "broken"] {
        let path = format!("~/.openclaw/skills/{name}/SKILL.md");
        let found = result(&c, &path, name);
        assert_eq!(
            (found.0, found.1),
            ("Invalid", "Invalid declaration"),
            "{name}"
        );
    }
    let prose = fact(&c, "~/.openclaw/skills/prose/SKILL.md", "prose");
    assert_eq!(prose.state.key(), "Selected");
    assert_eq!(prose.description.as_deref(), Some("Use when: asked"));
}

#[test]
fn requirements_decide_what_can_be_said() {
    let f = Fixture::new();
    for (name, metadata) in [
        ("system", r#"{"openclaw":{"os":["plan9"]}}"#),
        ("program", r#"{"openclaw":{"requires":{"bins":["gh"]}}}"#),
        (
            "always",
            r#"{"openclaw":{"always":true,"requires":{"bins":["gh"]}}}"#,
        ),
        (
            "setting",
            r#"{"openclaw":{"requires":{"config":["talk.provider"]}}}"#,
        ),
        (
            "key",
            r#"{"openclaw":{"primaryEnv":"A_KEY","skillKey":"renamed","requires":{"env":["A_KEY"]}}}"#,
        ),
    ] {
        f.home(
            &format!(".openclaw/skills/{name}/SKILL.md"),
            &format!("---\nname: {name}\ndescription: x\nmetadata: {metadata}\n---\n"),
        );
    }
    let c = with_config(&f, "{skills:{entries:{renamed:{apiKey:'private-key'}}}}");
    let of = |name: &str| {
        let found = result(&c, &format!("~/.openclaw/skills/{name}/SKILL.md"), name);
        (found.0, found.1)
    };
    assert_eq!(of("system"), ("Disabled", "Other system"));
    assert_eq!(of("program"), ("Unconfirmed", "Runtime required"));
    assert_eq!(of("always"), ("Selected", "Declared here"));
    assert_eq!(of("setting"), ("Disabled", "Switched off"));
    assert_eq!(of("key"), ("Selected", "Declared here"));
}

#[test]
fn folders_are_searched_to_a_fixed_depth() {
    let f = Fixture::new();
    for dir in [
        ".openclaw/skills/1/2/3/4/5/6",
        ".openclaw/skills/1/2/3/4/5/6x/7",
        ".openclaw/skills/.hidden/a",
        "extra/1/2",
        "extra/1/2x/3",
        "extra/skills/1/2/3",
    ] {
        f.home(
            &format!("{dir}/SKILL.md"),
            &named(dir.rsplit('/').next().unwrap()),
        );
    }
    // Stop searching inside a skill directory.
    f.home(
        ".openclaw/skills/1/2/3/4/5/6/inner/SKILL.md",
        &named("inner"),
    );
    let c = with_config(&f, "{skills:{load:{extraDirs:['~/extra']}}}");
    let mut found: Vec<_> = c
        .listed("Skills")
        .into_iter()
        .filter(|(path, _)| *path != CONFIG)
        .map(|(path, _)| path)
        .collect();
    found.sort_unstable();
    assert_eq!(
        found,
        [
            "~/.openclaw/skills/1/2/3/4/5/6/SKILL.md",
            "~/extra/1/2/SKILL.md",
            "~/extra/skills/1/2/3/SKILL.md",
        ]
    );
}

#[test]
fn links_are_followed_only_from_personal_sources() {
    let f = Fixture::new();
    let team = f.home("team/demo/SKILL.md", &named("demo"));
    let file = f.home("team/file/SKILL.md", &named("file"));
    f.link(team.parent().unwrap(), ".openclaw/skills/demo");
    f.link(&file, ".openclaw/skills/file/SKILL.md");
    f.link(team.parent().unwrap(), ".openclaw/workspace/skills/linked");
    let c = with_config(&f, "{}");
    assert_eq!(result(&c, &at(".openclaw/skills"), "demo"), HERE);
    for (path, name) in [
        // The entry file itself can't link outside the skill directory.
        ("~/.openclaw/skills/file/SKILL.md", "file"),
        ("~/.openclaw/workspace/skills/linked", "linked"),
    ] {
        assert_eq!(
            result(&c, path, name),
            ("Disabled", "Link not loaded", None)
        );
    }
    // If the configuration allows some link targets, we can't be certain the skill won't load.
    let c = with_config(&f, "{skills:{load:{allowSymlinkTargets:['~/team']}}}");
    let linked = fact(&c, "~/.openclaw/workspace/skills/linked", "linked");
    assert_eq!(linked.state.key(), "Unconfirmed");
}

#[test]
fn the_limit_counts_usable_files_in_directory_order_per_source() {
    let f = Fixture::new();
    for n in (1..=201).rev() {
        f.home(
            &format!(".openclaw/skills/s{n:03}/SKILL.md"),
            &named(&format!("skill{}", 202 - n)),
        );
    }
    f.home(
        ".openclaw/skills/a/SKILL.md",
        "---\nname: no-description\n---\n",
    );
    f.home(".agents/skills/other/SKILL.md", &named("other"));
    let c = with_config(&f, "{}");
    assert_eq!(
        result(&c, "~/.openclaw/skills/s200/SKILL.md", "skill2"),
        HERE
    );
    assert_eq!(
        result(&c, "~/.openclaw/skills/s201/SKILL.md", "skill1"),
        ("Disabled", "Over limit", None)
    );
    let c = with_config(&f, "{skills:{limits:{maxSkillsLoadedPerSource:1}}}");
    assert_eq!(
        result(&c, "~/.openclaw/skills/s001/SKILL.md", "skill201"),
        HERE
    );
    assert_eq!(
        result(&c, "~/.openclaw/skills/s002/SKILL.md", "skill200"),
        ("Disabled", "Over limit", Some(CONFIG))
    );
    assert_eq!(result(&c, "~/.agents/skills/other/SKILL.md", "other"), HERE);
}
