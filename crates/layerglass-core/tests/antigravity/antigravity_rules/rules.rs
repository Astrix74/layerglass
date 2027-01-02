//! How rule files load.
use super::*;

#[test]
fn a_rule_needs_a_trigger_that_can_fire() {
    let f = Fixture::new();
    let add = |name: &str, header: &str| {
        f.home(
            &format!(".gemini/config/rules/{name}.md"),
            &format!("---\n{header}\n---\nbody"),
        );
    };
    add("always", "trigger: always_on");
    add("model", "trigger: model_decision\ndescription: when needed");
    add("vague", "trigger: model_decision");
    add("glob", "trigger: glob\nglobs: \"*.ts\"");
    add("alias", "trigger: glob\nglob: \"*.ts\"");
    add("empty", "trigger: glob");
    add("manual", "trigger: manual");
    add("camel", "trigger: alwaysOn");
    f.home(".gemini/config/rules/bare.md", "body");
    f.home(".gemini/config/rules/README.md", "about");
    f.home(".gemini/config/rules/deep/skipped.md", "body");
    let c = personal(&f);
    let of = |name: &str| {
        let name = format!("{name}.md");
        let fact = fact(&c, &format!("~/.gemini/config/rules/{name}"), &name);
        (fact.state.key(), fact.reason.key(), fact.value.as_deref())
    };
    assert_eq!(
        of("always"),
        ("Selected", "Declared here", Some("always_on"))
    );
    assert_eq!(
        of("model"),
        ("Selected", "Declared here", Some("model_decision"))
    );
    assert_eq!(
        of("vague"),
        ("Unconfirmed", "Invalid declaration", Some("model_decision"))
    );
    assert_eq!(of("glob"), ("Selected", "Declared here", Some("glob")));
    assert_eq!(of("alias"), ("Selected", "Declared here", Some("glob")));
    assert_eq!(of("empty"), ("Invalid", "Invalid declaration", None));
    // The CLI doesn't support mentioning rules, so this rule won't load.
    assert_eq!(of("manual"), ("Disabled", "Not read", Some("manual")));
    assert_eq!(of("camel"), ("Invalid", "Invalid declaration", None));
    assert_eq!(of("bare"), ("Invalid", "Invalid declaration", None));
    assert_eq!(of("README"), ("Disabled", "Not read", None));
    assert!(!paths(&c).iter().any(|path| path.contains("deep")));
}

#[test]
fn standalone_files_are_always_loaded() {
    let f = Fixture::new();
    f.home(".gemini/GEMINI.md", "---\ndescription: [\n---\nbody");
    f.home(".gemini/config/AGENTS.md", "---\nsummary: short\n---\nbody");
    f.home(".gemini/AGENTS.md", &"a".repeat(24_001));
    let c = personal(&f);
    assert_eq!(result(&c, "~/.gemini/GEMINI.md", "GEMINI.md"), HERE);
    let summary = fact(&c, "~/.gemini/config/AGENTS.md", "AGENTS.md");
    assert_eq!(summary.description.as_deref(), Some("short"));
    assert_eq!(
        state(&c, "~/.gemini/AGENTS.md", "AGENTS.md"),
        ("Selected", "Truncated")
    );
}

#[test]
fn old_workflows_are_listed_by_file_name() {
    let f = Fixture::new();
    f.home(".gemini/config/global_workflows/ship.md", "steps");
    f.home("repo/.agents/workflows/ship.md", "steps");
    let c = trusted(&f, "repo");
    // Keep both copies. No published rule resolves duplicate workflow names.
    for path in [
        "~/.gemini/config/global_workflows/ship.md",
        "~/repo/.agents/workflows/ship.md",
    ] {
        assert_eq!(result(&c, path, "ship"), HERE);
    }
}

#[test]
fn includes_replace_markup_with_body_bytes_before_the_limit() {
    let f = Fixture::new();
    let path = "~/.gemini/AGENTS.md";
    let instructions = ".gemini/AGENTS.md";
    let body = "字".repeat(4_000);
    f.home(
        ".gemini/docs/guide.md",
        &format!("---\r\ntitle: guide\r\n---\r\n{body}"),
    );
    let twice = "@[one](docs/guide.md)@[two](docs/guide.md)";
    f.home(instructions, twice);
    let c = personal(&f);
    assert_eq!(result(&c, path, "AGENTS.md"), HERE);
    assert_eq!(
        paths(&c)
            .iter()
            .filter(|p| **p == "~/.gemini/docs/guide.md")
            .count(),
        1
    );
    assert_eq!(
        result(&c, "~/.gemini/docs/guide.md", "guide.md"),
        ("Selected", "Included files", Some(path))
    );
    f.home(instructions, &format!("!{twice}"));
    assert_eq!(
        state(&personal(&f), path, "AGENTS.md"),
        ("Selected", "Truncated")
    );
    f.home(".gemini/empty.md", "");
    f.home(
        instructions,
        &format!("{}@[empty](empty.md)", "a".repeat(24_000)),
    );
    assert_eq!(result(&personal(&f), path, "AGENTS.md"), HERE);
}

#[test]
fn rules_resolve_includes_from_the_rule_directory_and_global_home() {
    let f = Fixture::new();
    let text = "z".repeat(24_001);
    f.home("shared/guide.md", &text);
    f.home(".gemini/config/GEMINI.md", "@[note](~/shared/guide.md)");
    f.home("repo/.agents/rules/docs/guide.md", &text);
    f.home(
        "repo/.agents/rules/local.md",
        "---\ntrigger: always_on\n---\n@[guide](docs/guide.md)",
    );
    f.home(
        "repo/AGENTS.md",
        "look at @missing.md and [normal](docs/guide.md)",
    );
    let c = trusted(&f, "repo");
    for (path, name) in [
        ("~/.gemini/config/GEMINI.md", "GEMINI.md"),
        ("~/repo/.agents/rules/local.md", "local.md"),
    ] {
        assert_eq!(state(&c, path, name), ("Selected", "Truncated"));
    }
    assert_eq!(result(&c, "~/repo/AGENTS.md", "AGENTS.md"), HERE);
}

#[test]
fn project_includes_never_read_outside_files_or_credentials() {
    let f = Fixture::new();
    let target = f.home("private/outside.md", &"x".repeat(24_001));
    f.link(&target, "repo/escape.md");
    let hidden = f.home("repo/.private/notes.md", "private");
    f.link(&hidden, "repo/alias.md");
    f.home("repo/.env", "token=fixture-private-key");
    for path in [
        "../private/outside.md",
        "~/private/outside.md",
        target.to_str().unwrap(),
        "escape.md",
        "alias.md",
        ".env",
        "missing.md",
    ] {
        f.home("repo/AGENTS.md", &format!("@[note]({path})"));
        let c = trusted(&f, "repo");
        assert_eq!(
            state(&c, "~/repo/AGENTS.md", "AGENTS.md"),
            ("Unconfirmed", "Incomplete source"),
            "{path}"
        );
        assert!(
            !paths(&c)
                .iter()
                .any(|file| file.ends_with("outside.md") || file.ends_with(".env"))
        );
        assert!(!paths(&c).contains(&"~/repo/escape.md"));
        assert!(!paths(&c).contains(&"~/repo/alias.md"));
    }
}

#[test]
fn unreadable_and_nested_references_do_not_claim_a_size() {
    let f = Fixture::new();
    f.home(".gemini/AGENTS.md", "@[note](note.md)");
    f.bytes(".gemini/note.md", &[0xff, 0]);
    let path = "~/.gemini/AGENTS.md";
    assert_eq!(
        result(&personal(&f), path, "AGENTS.md"),
        (
            "Unconfirmed",
            "Incomplete source",
            Some("~/.gemini/note.md")
        )
    );
    f.home(".gemini/note.md", "@[next](secret.md)");
    f.home(".gemini/secret.md", "unread");
    let c = personal(&f);
    assert_eq!(
        state(&c, path, "AGENTS.md"),
        ("Unconfirmed", "Runtime required")
    );
    assert!(!paths(&c).contains(&"~/.gemini/secret.md"));
}

#[test]
fn an_inactive_rule_does_not_expand_its_references() {
    let f = Fixture::new();
    f.home("repo/AGENTS.md", "@[note](note.md)");
    f.home("repo/note.md", "test");
    let c = opened(&f, "repo");
    assert_eq!(
        state(&c, "~/repo/AGENTS.md", "AGENTS.md"),
        ("Unconfirmed", "Trust required")
    );
    assert!(!paths(&c).contains(&"~/repo/note.md"));
}

#[test]
fn project_rule_names_do_not_bypass_activation() {
    let f = Fixture::new();
    f.home(
        "repo/.agents/rules/AGENTS.md",
        "---\ntrigger: manual\n---\nmanual",
    );
    f.home("repo/.agents/rules/GEMINI.md", "no trigger");
    let c = trusted(&f, "repo");
    assert_eq!(
        state(&c, "~/repo/.agents/rules/AGENTS.md", "AGENTS.md"),
        ("Disabled", "Not read")
    );
    assert_eq!(
        state(&c, "~/repo/.agents/rules/GEMINI.md", "GEMINI.md"),
        ("Invalid", "Invalid declaration")
    );
}

#[test]
fn root_agent_rule_is_always_active() {
    let f = Fixture::new();
    f.home("repo/AGENTS.md", "body");
    assert_eq!(
        result(&trusted(&f, "repo"), "~/repo/AGENTS.md", "AGENTS.md"),
        HERE
    );
}

#[test]
fn agent_directory_rule_is_always_active() {
    let f = Fixture::new();
    f.home("repo/.agents/AGENTS.md", "body");
    assert_eq!(
        result(
            &trusted(&f, "repo"),
            "~/repo/.agents/AGENTS.md",
            "AGENTS.md"
        ),
        HERE
    );
}

#[test]
fn plugin_agent_and_gemini_rules_are_always_active() {
    let f = Fixture::new();
    f.home(
        ".gemini/config/plugins/kit/plugin.json",
        r#"{"name":"kit"}"#,
    );
    for name in ["AGENTS.md", "GEMINI.md"] {
        let path = format!(".gemini/config/plugins/kit/rules/{name}");
        f.home(&path, "body");
        assert_eq!(
            result(&personal(&f), &format!("~/{path}"), name).0,
            "Selected"
        );
    }
}
