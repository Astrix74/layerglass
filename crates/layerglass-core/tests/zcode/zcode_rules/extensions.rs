//! Tests discovery scope, front matter, disable switches, and handling of duplicate names for
//! skills, commands, and subagents.
use super::*;

#[test]
fn skills_come_from_the_folder_itself_and_its_direct_children() {
    let f = Fixture::new();
    f.home(
        ".zcode/skills/SKILL.md",
        "Use the folder name when there's no front matter",
    );
    f.home(".zcode/skills/review/SKILL.md", &named("Shown Name"));
    f.home(".zcode/skills/.system/SKILL.md", &named("builtin"));
    f.home(".agents/skills/plain/SKILL.md", "body");
    for ignored in [
        "skills/group/nested/SKILL.md",
        "skills/.hidden/SKILL.md",
        "skills/build/SKILL.md",
        "skills/node_modules/SKILL.md",
        "skills/notes.md",
    ] {
        f.home(&format!(".zcode/{ignored}"), &named("ignored"));
    }
    let c = personal(&f);
    assert!(!c.incomplete);
    let mut names: Vec<_> = c.listed("Skills").iter().map(|(_, name)| *name).collect();
    names.sort_unstable();
    assert_eq!(names, ["Shown Name", "builtin", "plain", "skills"]);
}

#[test]
fn skill_headers_follow_the_flat_format() {
    let f = Fixture::new();
    let valid = [
        // Standard YAML rejects the colon and unescaped quotes in these values.
        (
            "colon",
            "---\nname: colon\ndescription: Use when: anything\n---\n",
        ),
        ("quoted", "---\nname: 'quoted'\ndescription: \"x\"\n---\n"),
        (
            "folded",
            "---\nname: folded\ndescription: >-\n  first\n  second\n---\n",
        ),
        (
            "repeated",
            "---\nname: first\nname: repeated\ndescription: x\n---\n",
        ),
        (
            "windows",
            "\u{feff}---\r\nname: windows\r\ndescription: x\r\n---\r\n",
        ),
        // Treat both unclosed and empty front matter as absent.
        ("unclosed", "---\nname: other\n"),
        ("empty-header", "---\n---\nbody"),
    ];
    let invalid = [
        ("no-name", "---\ndescription: x\n---\n"),
        ("no-description", "---\nname: no-description\n---\n"),
        (
            "empty-quotes",
            "---\nname: empty-quotes\ndescription: \"\"\n---\n",
        ),
        ("indented", "---\n  name: indented\n  description: x\n---\n"),
        (
            "late-empty",
            "---\nname: a\ndescription: x\ndescription:\n---\n",
        ),
    ];
    for (name, text) in valid.iter().chain(&invalid) {
        f.home(&format!(".zcode/skills/{name}/SKILL.md"), text);
    }
    let c = personal(&f);
    for (name, _) in valid {
        let path = format!("~/.zcode/skills/{name}/SKILL.md");
        assert_eq!(result(&c, &path, name), HERE, "{name}");
    }
    for (name, _) in invalid {
        let path = format!("~/.zcode/skills/{name}/SKILL.md");
        assert_eq!(
            result(&c, &path, name),
            ("Invalid", "Invalid declaration", None),
            "{name}"
        );
    }
}

#[test]
fn a_header_longer_than_the_read_limit_is_not_guessed() {
    let f = Fixture::new();
    let long = format!("---\nname: long\nnote: {}\n---\n", "x".repeat(5000));
    f.home(".zcode/skills/long/SKILL.md", &long);
    f.home(".agents/skills/long/SKILL.md", &named("long"));
    let c = personal(&f);
    let path = "~/.zcode/skills/long/SKILL.md";
    assert_eq!(
        result(&c, path, "long"),
        ("Unconfirmed", "Incomplete source", None)
    );
    // It's also unclear whether a later skill with the same name is overridden.
    assert_eq!(
        result(&c, "~/.agents/skills/long/SKILL.md", "long"),
        ("Unconfirmed", "Incomplete source", Some(path))
    );
}

#[test]
fn the_first_skill_source_wins_by_declared_name() {
    let f = Fixture::new();
    f.home("repo/.git/HEAD", "ref: refs/heads/main");
    f.home("more/shared/SKILL.md", &named("lint"));
    f.home(
        ".zcode/cli/config.json",
        r#"{"skills":{"roots":["~/more"]}}"#,
    );
    let sources = [
        "more/shared/SKILL.md",
        ".zcode/skills/a/SKILL.md",
        ".agents/skills/b/SKILL.md",
        "repo/app/.zcode/skills/c/SKILL.md",
        "repo/app/.agents/skills/d/SKILL.md",
        "repo/.zcode/skills/e/SKILL.md",
        "repo/.agents/skills/f/SKILL.md",
    ];
    for path in &sources[1..] {
        f.home(path, &named("lint"));
    }
    for first in 0..sources.len() {
        let c = project_at(&f, "repo/app");
        let top = format!("~/{}", sources[first]);
        assert_eq!(fact(&c, &top, "lint").state, State::Selected, "{top}");
        for path in &sources[first + 1..] {
            assert_eq!(
                result(&c, &format!("~/{path}"), "lint"),
                ("Overridden", "Higher priority", Some(top.as_str()))
            );
        }
        // Rename the highest-priority `lint` skill so the next copy takes precedence.
        f.home(sources[first], &named("other"));
    }
}

#[test]
fn equal_names_in_one_folder_depend_on_the_disk_order() {
    let f = Fixture::new();
    f.home(".zcode/skills/a/SKILL.md", &named("lint"));
    f.home(".zcode/skills/b/SKILL.md", &named("lint"));
    f.home(".agents/skills/c/SKILL.md", &named("lint"));
    let c = personal(&f);
    let (a, b) = ("~/.zcode/skills/a/SKILL.md", "~/.zcode/skills/b/SKILL.md");
    assert_eq!(
        result(&c, a, "lint"),
        ("Unconfirmed", "Runtime required", Some(b))
    );
    assert_eq!(
        result(&c, b, "lint"),
        ("Unconfirmed", "Runtime required", Some(a))
    );
    // Both take precedence over the compatibility directory.
    assert_eq!(
        fact(&c, "~/.agents/skills/c/SKILL.md", "lint").state,
        State::Overridden
    );
}

#[test]
fn a_linked_skill_shares_the_result_of_the_same_file() {
    let f = Fixture::new();
    f.home(".agents/skills/lint/SKILL.md", &named("lint"));
    f.link(&f.path(".agents/skills/lint"), ".zcode/skills/lint");
    f.link(&f.path("missing"), ".zcode/skills/gone");
    let c = personal(&f);
    assert_eq!(result(&c, "~/.zcode/skills/lint/SKILL.md", "lint"), HERE);
    assert_eq!(result(&c, "~/.agents/skills/lint/SKILL.md", "lint"), HERE);
    // A broken symbolic link reports only its own problem.
    assert_eq!(
        fact(&c, "~/.zcode/skills/gone", "gone").state,
        State::Unconfirmed
    );
}

#[test]
fn skill_switches_match_the_entry_or_the_real_file_and_apply_before_names() {
    let f = Fixture::new();
    f.home(".zcode/skills/a/SKILL.md", &named("lint"));
    f.home(".agents/skills/b/SKILL.md", &named("lint"));
    f.home("library/c/SKILL.md", &named("linked"));
    f.link(&f.path("library/c"), ".zcode/skills/c");
    let path = |rel: &str| f.path(rel).to_string_lossy().into_owned();
    let config = serde_json::json!({
        "skill": { path(".zcode/skills/a/SKILL.md"): {"enable": false} },
        "skills": { path("library/c/SKILL.md"): {"enable": false} },
    });
    f.home(".zcode/cli/config.json", &config.to_string());
    let c = personal(&f);
    let off = ("Disabled", "Switched off", Some(CONFIG));
    assert_eq!(result(&c, "~/.zcode/skills/a/SKILL.md", "lint"), off);
    assert_eq!(result(&c, "~/.zcode/skills/c/SKILL.md", "linked"), off);
    // A disabled copy no longer competes with others of the same name.
    assert_eq!(result(&c, "~/.agents/skills/b/SKILL.md", "lint"), HERE);
}

#[test]
fn project_switches_replace_personal_ones_for_the_same_file() {
    let f = Fixture::new();
    for name in ["a", "b", "c"] {
        f.home(&format!(".zcode/skills/{name}/SKILL.md"), &named(name));
    }
    let path = |name: &str| {
        let path = f.path(&format!(".zcode/skills/{name}/SKILL.md"));
        path.to_string_lossy().into_owned()
    };
    let config = serde_json::json!({"skills": {
        path("a"): {"enable": false}, path("b"): {"enable": false},
    }});
    f.home(".zcode/cli/config.json", &config.to_string());
    // The project reenables only a and also disables c. The personal setting that disables b
    // remains in effect.
    let config = serde_json::json!({"skills": {
        path("a"): {"enable": true}, path("c"): {"enable": false},
    }});
    f.home("repo/.zcode/config.json", &config.to_string());
    let c = project(&f);
    let entry = |name| result(&c, &format!("~/.zcode/skills/{name}/SKILL.md"), name);
    assert_eq!(entry("a"), HERE);
    assert_eq!(entry("b"), ("Disabled", "Switched off", Some(CONFIG)));
    assert_eq!(entry("c"), ("Disabled", "Switched off", Some(PROJECT)));
}

#[test]
fn feature_switches_only_work_in_the_personal_file() {
    let f = Fixture::new();
    f.home(".zcode/skills/a/SKILL.md", &named("a"));
    f.home(".zcode/agents/b.md", &named("b"));
    f.home(".zcode/commands/c.md", "body");
    let off = r#"{"features":{"skill":false,"subagent":false}}"#;
    f.home("repo/.zcode/config.json", off);
    let c = project(&f);
    assert_eq!(result(&c, "~/.zcode/skills/a/SKILL.md", "a"), HERE);
    assert_eq!(result(&c, "~/.zcode/agents/b.md", "b"), HERE);
    assert_eq!(
        result(&c, PROJECT, "features.skill"),
        ("Disabled", "Not read", None)
    );

    f.home(".zcode/cli/config.json", off);
    let c = project(&f);
    let closed = ("Disabled", "Switched off", Some(CONFIG));
    assert_eq!(result(&c, "~/.zcode/skills/a/SKILL.md", "a"), closed);
    assert_eq!(result(&c, "~/.zcode/agents/b.md", "b"), closed);
    // Commands have no global switch.
    assert_eq!(result(&c, "~/.zcode/commands/c.md", "c"), HERE);

    f.home(".zcode/cli/config.json", r#"{"skills":{"enabled":false}}"#);
    let c = personal(&f);
    assert_eq!(result(&c, "~/.zcode/skills/a/SKILL.md", "a"), closed);
}

#[test]
fn command_names_join_folders_and_must_use_plain_characters() {
    let f = Fixture::new();
    f.home(
        ".zcode/commands/Review/Deep.MD",
        "---\ndescription: x\n---\n",
    );
    f.home(".zcode/commands/.hidden/tool.md", "# Title");
    f.home(".zcode/commands/title-only.md", "\n#\n## Heading");
    f.home(".zcode/commands/多字节.md", "body");
    f.home(".zcode/commands/two words.md", "body");
    f.home(".zcode/commands/blank.md", "\n# \n- \n");
    f.home(
        ".zcode/commands/quoted.md",
        "---\ndescription: \"\"\n---\nbody",
    );
    let c = personal(&f);
    for (path, name) in [
        ("Review/Deep.MD", "review:deep"),
        ("title-only.md", "title-only"),
    ] {
        assert_eq!(result(&c, &format!("~/.zcode/commands/{path}"), name), HERE);
    }
    // ZCode also enters directories whose names start with a dot, but the resulting name is
    // invalid.
    let invalid = ("Invalid", "Invalid declaration", None);
    for path in [
        ".hidden/tool.md",
        "多字节.md",
        "two words.md",
        "blank.md",
        "quoted.md",
    ] {
        let path = format!("~/.zcode/commands/{path}");
        let file = c.files.iter().find(|file| file.path == path).unwrap();
        let first = c.first(file);
        assert_eq!(
            (first.state.key(), first.reason.key(), None::<&str>),
            invalid,
            "{path}"
        );
    }
}

#[test]
fn commands_prefer_personal_files_and_only_match_the_written_path() {
    let f = Fixture::new();
    f.home(".agents/commands/ship.md", "personal");
    f.home("repo/.zcode/commands/ship.md", "project");
    f.home("repo/.zcode/commands/plan.md", "project");
    f.home("library/note.md", "body");
    f.link(&f.path("library/note.md"), ".zcode/commands/note.md");
    let path = |rel: &str| f.path(rel).to_string_lossy().into_owned();
    let config = serde_json::json!({"command": {
        path("repo/.zcode/commands/plan.md"): {"enable": false},
        path("library/note.md"): {"enable": false},
    }});
    f.home(".zcode/cli/config.json", &config.to_string());
    let c = project(&f);
    let top = "~/.agents/commands/ship.md";
    assert_eq!(fact(&c, top, "ship").state, State::Selected);
    assert_eq!(
        result(&c, "~/repo/.zcode/commands/ship.md", "ship"),
        ("Overridden", "Higher priority", Some(top))
    );
    assert_eq!(
        result(&c, "~/repo/.zcode/commands/plan.md", "plan"),
        ("Disabled", "Switched off", Some(CONFIG))
    );
    // ZCode doesn't compare resolved link targets for commands, so this switch has no effect.
    assert_eq!(result(&c, "~/.zcode/commands/note.md", "note"), HERE);
}

#[test]
fn subagents_are_direct_regular_files_with_loose_headers() {
    let f = Fixture::new();
    let header = |extra: &str| format!("---\nname: x{extra}\n---\nbody");
    f.home(".zcode/agents/audit.markdown", &named("audit # comment"));
    f.home(
        ".zcode/agents/servers.md",
        &header("1\ndescription: d\nmcpServers: [docs, 'my wiki']"),
    );
    f.home(
        ".zcode/agents/list.md",
        &header("2\ndescription: d\nmcpServers:\n  - docs"),
    );
    f.home(".zcode/agents/nested/deep.md", &named("deep"));
    f.home(".agents/agents/other.md", &named("other"));
    f.home("library/linked.md", &named("linked"));
    f.link(&f.path("library/linked.md"), ".zcode/agents/linked.md");
    for (n, text) in [
        "No front matter".to_owned(),
        header(""),
        "---\nname: 12\ndescription: d\n---\n".to_owned(),
        "---\nname: true\ndescription: d\n---\n".to_owned(),
        "---\nname: [a]\ndescription: d\n---\n".to_owned(),
        header("\ndescription: d\nmcpServers: docs"),
        header("\ndescription: d\nmcpServers:"),
        header("\ndescription: d\nmcpServers:\n  docs:\n    command: x"),
        header("\ndescription: d\nmcpServers: [{docs: x}]"),
    ]
    .iter()
    .enumerate()
    {
        f.home(&format!(".zcode/agents/bad{n}.md"), text);
    }
    let c = personal(&f);
    for (file, name) in [
        ("audit.markdown", "audit"),
        ("servers.md", "x1"),
        ("list.md", "x2"),
    ] {
        assert_eq!(result(&c, &format!("~/.zcode/agents/{file}"), name), HERE);
    }
    for n in 0..9 {
        assert_eq!(
            result(
                &c,
                &format!("~/.zcode/agents/bad{n}.md"),
                &format!("bad{n}")
            ),
            ("Invalid", "Invalid declaration", None),
            "{n}"
        );
    }
    assert_eq!(
        result(&c, "~/.zcode/agents/linked.md", "linked.md"),
        ("Disabled", "Link not loaded", None)
    );
    let paths: Vec<_> = c.files.iter().map(|file| file.path.as_str()).collect();
    assert!(
        !paths
            .iter()
            .any(|path| path.contains("deep") || path.contains("other"))
    );
}

#[test]
fn project_subagents_replace_personal_ones_and_only_personal_ones_can_be_disabled() {
    let f = Fixture::new();
    f.home("repo/.git/HEAD", "ref: refs/heads/main");
    f.home(".zcode/agents/a.md", &named("Audit"));
    f.home(".zcode/agents/b.md", &named("plan"));
    f.home(".zcode/agents/c.md", &named("Case"));
    f.home("repo/app/.zcode/agents/a.md", &named("Audit"));
    f.home("repo/app/.zcode/agents/c.md", &named("case"));
    f.home("repo/app/.zcode/agents/d.md", &named("team"));
    // ZCode doesn't search parent directories for subagents.
    f.home("repo/.zcode/agents/parent.md", &named("parent"));
    f.home(
        ".zcode/v2/agents-state.json",
        r#"{"disabledAgentIds":["user:user:plan","user:user:team"]}"#,
    );
    let c = project_at(&f, "repo/app");
    let top = "~/repo/app/.zcode/agents/a.md";
    assert_eq!(fact(&c, top, "Audit").state, State::Selected);
    assert_eq!(
        result(&c, "~/.zcode/agents/a.md", "Audit"),
        ("Overridden", "Higher priority", Some(top))
    );
    assert_eq!(
        result(&c, "~/.zcode/agents/b.md", "plan"),
        (
            "Disabled",
            "Switched off",
            Some("~/.zcode/v2/agents-state.json")
        )
    );
    // Names are case-sensitive, so both copies are usable.
    assert_eq!(result(&c, "~/.zcode/agents/c.md", "Case"), HERE);
    assert_eq!(result(&c, "~/repo/app/.zcode/agents/c.md", "case"), HERE);
    assert_eq!(result(&c, "~/repo/app/.zcode/agents/d.md", "team"), HERE);
    assert!(c.files.iter().all(|file| !file.path.contains("parent")));
}

#[test]
fn a_linked_subagent_folder_depends_on_the_client() {
    let expected = [
        (None, ("Unconfirmed", "Entry point required", None)),
        (Some(false), HERE),
        (Some(true), ("Disabled", "Link not loaded", None)),
    ];
    for (client, result_) in expected {
        let f = Fixture::new();
        install(&f, client);
        f.home("library/a.md", &named("a"));
        f.link(&f.path("library"), ".zcode/agents");
        assert_eq!(result(&personal(&f), "~/.zcode/agents/a.md", "a"), result_);
    }
}

#[test]
fn the_storage_folder_moves_subagents_but_not_skills() {
    let f = Fixture::new();
    f.home(
        ".zcode/cli/config.json",
        r#"{"storage":{"dir":"~/zcode-data"}}"#,
    );
    f.home(".zcode/agents/old.md", &named("old"));
    f.home(".zcode/skills/a/SKILL.md", &named("a"));
    f.home("zcode-data/agents/new.md", &named("new"));
    f.home("zcode-data/skills/b/SKILL.md", &named("b"));
    let c = personal(&f);
    assert_eq!(
        result(&c, "~/zcode-data/agents/new.md", "new"),
        ("Selected", "Declared here", Some(CONFIG))
    );
    assert_eq!(
        result(&c, "~/.zcode/agents/old.md", "old"),
        ("Disabled", "Not read", None)
    );
    assert_eq!(result(&c, "~/.zcode/skills/a/SKILL.md", "a"), HERE);
    assert!(c.files.iter().all(|file| !file.path.contains("skills/b")));
    assert_eq!(
        setting(&c, CONFIG, "storage.dir").value.text,
        "~/zcode-data"
    );

    for (dir, reason) in [
        ("/opt/zcode-data", "Outside scope"),
        ("data", "Entry point required"),
        ("~/credentials/zcode", "Outside scope"),
    ] {
        let config = serde_json::json!({"storage": {"dir": dir}});
        f.home(".zcode/cli/config.json", &config.to_string());
        let c = personal(&f);
        assert_eq!(
            result(&c, CONFIG, "storage.dir"),
            ("Unconfirmed", reason, None)
        );
        assert!(c.incomplete);
    }
    for dir in ["~/.zcode", "   "] {
        let config = serde_json::json!({"storage": {"dir": dir}});
        f.home(".zcode/cli/config.json", &config.to_string());
        assert_eq!(result(&personal(&f), "~/.zcode/agents/old.md", "old"), HERE);
    }
}

#[test]
fn unreadable_skill_roots_leave_other_skills_unconfirmed() {
    let f = Fixture::new();
    f.home(".zcode/skills/a/SKILL.md", &named("a"));
    f.home(".zcode/commands/b.md", "body");
    f.home(
        ".zcode/cli/config.json",
        r#"{"skills":{"roots":["/opt/shared-skills"]}}"#,
    );
    let c = personal(&f);
    assert_eq!(
        result(&c, "~/.zcode/skills/a/SKILL.md", "a"),
        ("Unconfirmed", "Incomplete source", Some(CONFIG))
    );
    assert_eq!(result(&c, "~/.zcode/commands/b.md", "b"), HERE);
}

#[test]
fn relative_file_switches_follow_the_open_directory() {
    let f = Fixture::new();
    f.home(&CONFIG[2..],r#"{"skill":{".zcode/skills/hello/SKILL.md":{"enable":false}},"command":{".zcode/commands/hello.md":{"enable":false}}}"#);
    for root in ["", "repo/sub/"] {
        f.home(
            &format!("{root}.zcode/skills/hello/SKILL.md"),
            &named("hello"),
        );
        f.home(&format!("{root}.zcode/commands/hello.md"), "Hello");
    }
    let local = project_at(&f, "repo/sub");
    let home = personal(&f);
    for path in [".zcode/skills/hello/SKILL.md", ".zcode/commands/hello.md"] {
        assert_eq!(
            fact(&local, &format!("~/repo/sub/{path}"), "hello").state,
            State::Disabled
        );
        assert_eq!(
            fact(&local, &format!("~/{path}"), "hello").state,
            State::Selected
        );
        assert_eq!(
            fact(&home, &format!("~/{path}"), "hello").state,
            State::Unconfirmed
        );
    }
}
