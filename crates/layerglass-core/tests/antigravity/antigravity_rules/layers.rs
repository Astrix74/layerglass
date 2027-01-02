//! Source order, repository boundaries, and trust.
use super::*;

fn skill(dir: &str) -> String {
    format!("~/{dir}/demo/SKILL.md")
}

#[test]
fn closer_sources_replace_skills_with_the_same_name() {
    // From lowest to highest priority.
    let sources = [
        ".agents/skills",
        "shared",
        ".gemini/config/skills",
        "repo/listed",
        "repo/.agents/skills",
        "repo/people/dev/.agents/skills",
        ".gemini/skills",
    ];
    let mut f = Fixture::new();
    f.roots.user_name = Some("dev".into());
    f.home("repo/.git/HEAD", "");
    f.home(
        ".gemini/config/skills.json",
        r#"{"entries":[{"path":"~/shared"}]}"#,
    );
    f.home(
        "repo/.agents/skills.json",
        r#"{"entries":[{"path":"listed"}]}"#,
    );
    f.home(
        "repo/.gemini/config.json",
        r#"{"personal_customization_dir":"people/{user}"}"#,
    );
    // Add one higher-priority source at a time. Each should override all preceding sources.
    for (n, dir) in sources.iter().enumerate() {
        f.home(&format!("{dir}/demo/SKILL.md"), &named("demo"));
        let c = trusted(&f, "repo");
        let top = skill(dir);
        assert_eq!(fact(&c, &top, "demo").state.key(), "Selected", "{dir}");
        for lower in &sources[..n] {
            let found = result(&c, &skill(lower), "demo");
            assert_eq!(
                (found.0, found.1),
                ("Overridden", "Higher priority"),
                "{lower} and {dir}"
            );
            assert_eq!(found.2, Some(top.as_str()), "{lower} and {dir}");
        }
    }
}

#[test]
fn sources_without_a_published_order_stay_open() {
    let f = Fixture::new();
    f.home("repo/.git/HEAD", "");
    for dir in ["repo/.agents", "repo/app/_agents"] {
        f.home(&format!("{dir}/agents/audit.md"), &named("audit"));
    }
    for dir in [".gemini/skills", ".gemini/antigravity-cli/skills"] {
        f.home(&format!("{dir}/demo/SKILL.md"), &named("demo"));
    }
    let c = trusted(&f, "repo/app");
    let agents = [
        "~/repo/.agents/agents/audit.md",
        "~/repo/app/_agents/agents/audit.md",
    ];
    let skills = [
        skill(".gemini/skills"),
        skill(".gemini/antigravity-cli/skills"),
    ];
    let skills = [skills[0].as_str(), skills[1].as_str()];
    for ([a, b], name) in [(agents, "audit"), (skills, "demo")] {
        for (path, other) in [(a, b), (b, a)] {
            assert_eq!(
                result(&c, path, name),
                ("Unconfirmed", "Runtime required", Some(other))
            );
        }
    }
}

#[test]
fn folders_are_read_up_to_the_repository_root() {
    let f = Fixture::new();
    f.home("AGENTS.md", "outside");
    f.home("repo/.git/HEAD", "");
    for dir in ["repo", "repo/app", "repo/app/src"] {
        f.home(&format!("{dir}/AGENTS.md"), dir);
        f.home(
            &format!("{dir}/.agent/rules/a.md"),
            "---\ntrigger: always_on\n---\n",
        );
    }
    let c = trusted(&f, "repo/app");
    let found: Vec<_> = paths(&c)
        .into_iter()
        .filter(|path| path.contains(".md"))
        .collect();
    assert_eq!(
        found,
        [
            "~/repo/AGENTS.md",
            "~/repo/.agent/rules/a.md",
            "~/repo/app/AGENTS.md",
            "~/repo/app/.agent/rules/a.md",
        ]
    );
    // Without a repository, check only the open directory.
    let f = Fixture::new();
    f.home("repo/AGENTS.md", "parent");
    f.home("repo/app/AGENTS.md", "own");
    let c = trusted(&f, "repo/app");
    assert!(!paths(&c).contains(&"~/repo/AGENTS.md"));
}

#[test]
fn a_project_must_be_trusted_before_anything_in_it_loads() {
    let f = Fixture::new();
    f.home(".gemini/config/skills/demo/SKILL.md", &named("demo"));
    f.home("repo/.agents/skills/demo/SKILL.md", &named("demo"));
    f.home("repo/AGENTS.md", "rules");
    let own = skill("repo/.agents/skills");
    let c = opened(&f, "repo");
    for (path, name) in [("~/repo/AGENTS.md", "AGENTS.md"), (own.as_str(), "demo")] {
        assert_eq!(state(&c, path, name), ("Unconfirmed", "Trust required"));
    }
    // If the project skill is unconfirmed, the personal skill with the same name is unconfirmed
    // too.
    assert_eq!(
        result(&c, &skill(".gemini/config/skills"), "demo"),
        ("Unconfirmed", "Trust required", Some(own.as_str()))
    );
    let c = trusted(&f, "repo");
    assert_eq!(fact(&c, &own, "demo").state.key(), "Selected");
    assert_eq!(result(&c, "~/repo/AGENTS.md", "AGENTS.md"), HERE);
}

#[test]
fn the_personal_folder_must_stay_inside_the_repository() {
    let key = "personal_customization_dir";
    let config = "~/repo/.gemini/config.json";
    for (dir, user, expected) in [
        ("people/{user}", None, ("Unconfirmed", "Runtime required")),
        (
            "people/{user}",
            Some("nobody"),
            ("Unconfirmed", "Incomplete source"),
        ),
        ("../people/dev", None, ("Unconfirmed", "Outside scope")),
        ("", None, ("Invalid", "Invalid declaration")),
        ("people/dev", None, ("Selected", "Declared here")),
    ] {
        let mut f = Fixture::new();
        f.roots.user_name = user.map(str::to_owned);
        for people in ["repo/people/dev", "people/dev"] {
            f.home(
                &format!("{people}/.agents/skills/demo/SKILL.md"),
                &named("demo"),
            );
        }
        f.home(
            "repo/.gemini/config.json",
            &format!(r#"{{"{key}":"{dir}"}}"#),
        );
        let c = trusted(&f, "repo");
        assert_eq!(state(&c, config, key), expected, "{dir}");
        let read = paths(&c).iter().any(|path| path.contains("people"));
        assert_eq!(read, expected.0 == "Selected", "{dir}");
    }
}

#[test]
fn one_version_of_a_skill_package_is_used() {
    let f = Fixture::new();
    let add = |dir: &str| {
        f.home(
            &format!(".gemini/config/skills/{dir}/SKILL.md"),
            &named("pack"),
        );
    };
    let path = |dir: &str| format!("~/.gemini/config/skills/{dir}/SKILL.md");
    for dir in [
        "pack/1.0.0",
        "pack/v2.1.0",
        "pack/2.0.0",
        "pack/notes",
        "pack/a/b",
    ] {
        add(dir);
    }
    let c = personal(&f);
    let best = path("pack/v2.1.0");
    assert_eq!(fact(&c, &best, "pack").state.key(), "Selected");
    for dir in ["pack/1.0.0", "pack/2.0.0"] {
        assert_eq!(
            result(&c, &path(dir), "pack"),
            ("Overridden", "Higher priority", Some(best.as_str()))
        );
    }
    // At this depth, only version directories are searched.
    assert_eq!(paths(&c).len(), 3);
    add("pack/stable");
    let c = personal(&f);
    assert_eq!(
        fact(&c, &path("pack/stable"), "pack").state.key(),
        "Selected"
    );
    assert_eq!(fact(&c, &best, "pack").state.key(), "Overridden");
}

#[test]
fn headers_decide_whether_an_item_loads() {
    let f = Fixture::new();
    for (path, text) in [
        ("skills/unnamed/SKILL.md", "---\ndescription: x\n---\n"),
        ("skills/bare/SKILL.md", "body"),
        ("skills/vague/SKILL.md", "---\nname: vague\n---\n"),
        ("agents/audit.md", "---\nname: audit\n---\n"),
        (
            "agents/pack/agent.md",
            "---\nname: pack\ndescription: x\n---\n",
        ),
        (
            "agents/pack/other.md",
            "---\nname: other\ndescription: x\n---\n",
        ),
        (
            "agents/research.md",
            "---\nname: research\ndescription: x\n---\n",
        ),
    ] {
        f.home(&format!(".gemini/config/{path}"), text);
    }
    let c = personal(&f);
    let of = |path: &str, name: &str| state(&c, &format!("~/.gemini/config/{path}"), name);
    assert_eq!(
        of("skills/unnamed/SKILL.md", "unnamed"),
        ("Selected", "Declared here")
    );
    assert_eq!(
        of("skills/bare/SKILL.md", "bare"),
        ("Invalid", "Invalid declaration")
    );
    assert_eq!(
        of("skills/vague/SKILL.md", "vague"),
        ("Unconfirmed", "Invalid declaration")
    );
    assert_eq!(
        of("agents/audit.md", "audit"),
        ("Invalid", "Invalid declaration")
    );
    assert_eq!(
        of("agents/pack/agent.md", "pack"),
        ("Selected", "Declared here")
    );
    // Built-in agents can't be overridden.
    assert_eq!(
        of("agents/research.md", "research"),
        ("Overridden", "Built-in first")
    );
    assert!(!paths(&c).iter().any(|path| path.ends_with("other.md")));
}

#[test]
fn project_links_must_stay_inside_the_folder() {
    let f = Fixture::new();
    f.home("elsewhere/AGENTS.md", "outside");
    f.link(&f.path("elsewhere"), "repo/.agents/rules");
    f.link(&f.path("elsewhere/AGENTS.md"), "repo/.agents/plugins.json");
    f.home("team/demo/SKILL.md", &named("demo"));
    f.link(&f.path("team/demo"), ".gemini/config/skills/demo");
    // Keep access valid until the body has been read.
    let grant = PreviewDirectory::open(&f.path("repo"), &f.roots).unwrap();
    let c = read(&f, "Antigravity CLI", Some(&grant));
    assert!(c.incomplete);
    let blocked: Vec<_> = c
        .files
        .iter()
        .filter(|file| c.first(file).problem.is_some())
        .collect();
    assert_eq!(blocked.len(), 2);
    assert!(blocked.iter().all(|file| c.blocked(file)));
    // Skills in personal directories can link elsewhere.
    assert_eq!(result(&c, &skill(".gemini/config/skills"), "demo"), HERE);
}

#[test]
fn opening_the_personal_folder_itself_lists_its_content_once() {
    let f = Fixture::new();
    let folder = "repo/people/dev/.agents";
    f.home("repo/.git/HEAD", "");
    f.home(
        "repo/.gemini/config.json",
        r#"{"personal_customization_dir":"people/dev"}"#,
    );
    f.home(&format!("{folder}/skills/demo/SKILL.md"), &named("demo"));
    f.home(
        &format!("{folder}/plugins/kit/plugin.json"),
        r#"{"name":"kit"}"#,
    );
    f.home(
        &format!("{folder}/agents.json"),
        r#"{"entries":[{"path":"shared/one.md"},{"path":"near/two.md"}]}"#,
    );
    f.home("repo/shared/one.md", &named("one"));
    f.home("repo/people/dev/near/two.md", &named("two"));
    let c = trusted(&f, "repo/people/dev");
    for name in ["demo", "kit", "one", "two"] {
        let items = c.items.iter().filter(|item| item.name == name);
        let states: Vec<_> = items.map(|item| declaration(item).state.key()).collect();
        assert_eq!(states, ["Selected"], "{name}");
    }
    let mut ids: Vec<_> = c.items.iter().map(|item| &item.id).collect();
    ids.sort();
    assert!(ids.windows(2).all(|pair| pair[0] != pair[1]));
}
