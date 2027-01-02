//! Agents, workspaces, and bootstrap files.
use super::*;

/// Bootstrap file names and states in report order.
fn guidance(c: &Reported) -> Vec<(&str, &str, &str)> {
    c.listed("Instructions")
        .into_iter()
        .map(|(path, name)| {
            let fact = fact(c, path, name);
            (path, fact.state.key(), fact.reason.key())
        })
        .collect()
}

#[test]
fn bootstrap_files_are_listed_in_the_order_they_are_read() {
    let f = Fixture::new();
    for name in [
        "USER",
        "AGENTS",
        "SOUL",
        "TOOLS",
        "HEARTBEAT",
        "BOOT",
        "MEMORY",
    ] {
        f.home(&format!(".openclaw/workspace/{name}.md"), "text");
    }
    let c = with_config(&f, "{}");
    let at = |name: &str| format!("~/.openclaw/workspace/{name}.md");
    let expected = [
        (at("AGENTS"), "Selected", "Declared here"),
        (at("SOUL"), "Selected", "Declared here"),
        (at("USER"), "Selected", "Declared here"),
        // This file from an older version is no longer read.
        (at("TOOLS"), "Disabled", "Not read"),
        (at("HEARTBEAT"), "Disabled", "Not read"),
        // The `boot-md` hook is off.
        (at("BOOT"), "Disabled", "Switched off"),
    ];
    let found = guidance(&c);
    let found: Vec<_> = found
        .iter()
        .map(|(path, a, b)| (path.to_string(), *a, *b))
        .collect();
    assert_eq!(found, expected);
    let c = with_config(&f, "{hooks:{internal:{entries:{'boot-md':{}}}}}");
    assert_eq!(result(&c, &at("BOOT"), "BOOT.md"), HERE);
}

#[test]
fn long_files_are_measured_in_characters() {
    let f = Fixture::new();
    // Each `字` takes three UTF-8 bytes, but 15,000 characters fit within the limit.
    f.home(".openclaw/workspace/AGENTS.md", &"字".repeat(15_000));
    f.home(".openclaw/workspace/SOUL.md", &"a".repeat(20_001));
    f.home(".openclaw/workspace/USER.md", &"a".repeat(4_001));
    let c = with_config(&f, "{}");
    let reason = |name: &str| {
        fact(&c, &format!("~/.openclaw/workspace/{name}"), name)
            .reason
            .key()
    };
    assert_eq!(reason("AGENTS.md"), "Declared here");
    assert_eq!(reason("SOUL.md"), "Truncated");
    assert_eq!(reason("USER.md"), "Truncated");
}

#[test]
fn each_agent_reads_its_own_workspace() {
    let f = Fixture::new();
    for dir in ["workspace", "workspace-work", "own"] {
        f.home(&format!(".openclaw/{dir}/AGENTS.md"), dir);
    }
    let c = with_config(
        &f,
        "{agents:{ownership:'explicit',entries:{home:{workspace:'~/.openclaw/workspace',name:'Home'},Work:{},own:{workspace:'~/.openclaw/own'}}}}",
    );
    assert!(!c.incomplete);
    let agents: Vec<_> = c
        .listed("Agents")
        .into_iter()
        .map(|(_, name)| name)
        .collect();
    assert_eq!(agents, ["Work", "home", "own"]);
    for (name, dir, scope) in [
        ("home", "~/.openclaw/workspace", "Default workspace"),
        ("Work", "~/.openclaw/workspace-work", "Configured workspace"),
        ("own", "~/.openclaw/own", "Configured workspace"),
    ] {
        assert_eq!(fact(&c, CONFIG, name).value.as_deref(), Some(dir));
        let file = fact(&c, &format!("{dir}/AGENTS.md"), "AGENTS.md");
        assert_eq!(file.scope.key(), scope);
        assert_eq!(file.state.key(), "Selected");
    }
    assert_eq!(
        fact(&c, CONFIG, "home").description.as_deref(),
        Some("Home")
    );
}

#[test]
fn a_moved_default_workspace_holds_one_folder_per_agent() {
    let f = Fixture::new();
    for dir in ["claw", "claw/two"] {
        f.home(&format!("{dir}/AGENTS.md"), dir);
    }
    f.home(".openclaw/workspace/AGENTS.md", "not used");
    let c = with_config(
        &f,
        "{agents:{ownership:'explicit',defaults:{workspace:'~/claw'},entries:{one:{workspace:'~/claw'},two:{}}}}",
    );
    assert_eq!(
        paths(&c),
        [CONFIG, "~/claw/AGENTS.md", "~/claw/two/AGENTS.md"]
    );
}

#[test]
fn a_workspace_outside_the_home_folder_is_not_read() {
    for (dir, reason) in [
        ("/srv/claw", "Outside scope"),
        ("claw", "Entry point required"),
        ("${CLAW}", "Runtime required"),
        ("~/.hidden/claw", "Outside scope"),
        ("~/credentials/claw", "Outside scope"),
        ("~", "Outside scope"),
    ] {
        let f = Fixture::new();
        f.home("AGENTS.md", "private");
        f.home(".hidden/claw/AGENTS.md", "private");
        f.home("credentials/claw/AGENTS.md", "private");
        let c = with_config(
            &f,
            &format!("{{agents:{{entries:{{a:{{workspace:'{dir}'}}}}}}}}"),
        );
        assert!(c.incomplete, "{dir}");
        assert_eq!(
            result(&c, CONFIG, "a"),
            ("Unconfirmed", reason, None),
            "{dir}"
        );
        assert_eq!(paths(&c), [CONFIG], "{dir}");
    }
}

#[test]
fn a_linked_workspace_is_read_only_inside_the_home_folder() {
    let f = Fixture::new();
    f.home("claw/SOUL.md", "soul");
    f.link(&f.path("claw"), ".openclaw/workspace");
    let c = with_config(&f, "{}");
    let soul = fact(&c, "~/.openclaw/workspace/SOUL.md", "SOUL.md");
    assert_eq!(soul.state.key(), "Selected");
    let f = Fixture::new();
    let outside = f.system("srv/claw/SOUL.md", "private");
    f.link(outside.parent().unwrap(), ".openclaw/workspace");
    let c = with_config(&f, "{}");
    assert!(c.incomplete);
    let soul = c
        .files
        .iter()
        .find(|file| file.path.ends_with("SOUL.md"))
        .unwrap();
    assert!(c.blocked(soul));
    assert_eq!(c.first(soul).reason.key(), "Link outside authorized scope");
}

#[test]
fn a_default_workspace_that_cannot_be_read_explains_why() {
    let f = Fixture::new();
    f.home(".openclaw/workspace/AGENTS.md", "not used");
    let name = "agents.defaults.workspace";
    let c = with_config(&f, "{agents:{defaults:{workspace:'/srv/claw'}}}");
    assert!(c.incomplete);
    assert_eq!(paths(&c), [CONFIG]);
    assert_eq!(
        result(&c, CONFIG, name),
        ("Unconfirmed", "Outside scope", None)
    );
    assert_eq!(setting(&c, CONFIG, name).text, "/srv/claw");
    // Every agent specifies its own workspace, so the default has no effect.
    let c = with_config(
        &f,
        "{agents:{defaults:{workspace:'/srv/claw'},entries:{a:{workspace:'~/.openclaw/a'}}}}",
    );
    assert_eq!(fact(&c, CONFIG, name).state.key(), "Overridden");
}

#[test]
fn guidance_that_no_agent_injects_is_switched_off() {
    let f = Fixture::new();
    f.home(".openclaw/workspace/AGENTS.md", "rules");
    let c = with_config(&f, "{agents:{defaults:{contextInjection:'never'}}}");
    assert_eq!(
        result(&c, "~/.openclaw/workspace/AGENTS.md", "AGENTS.md"),
        ("Disabled", "Switched off", Some(CONFIG))
    );
    // Another agent in the same workspace still uses it.
    let c = with_config(
        &f,
        "{agents:{ownership:'explicit',defaults:{workspace:'~/.openclaw/w'},entries:{\
          a:{workspace:'~/.openclaw/workspace',contextInjection:'never'},\
          b:{workspace:'~/.openclaw/workspace'}}}}",
    );
    assert_eq!(
        result(&c, "~/.openclaw/workspace/AGENTS.md", "AGENTS.md"),
        HERE
    );
}

#[test]
fn extra_bootstrap_files_must_keep_a_known_name() {
    let f = Fixture::new();
    f.home(".openclaw/workspace/team/AGENTS.md", "team");
    f.home(".openclaw/workspace/team/NOTES.md", "notes");
    f.home(".openclaw/workspace/team/SOUL.md", "soul");
    f.home(".openclaw/workspace/other/SOUL.md", "other");
    f.home(".openclaw/workspace/other/sub/IDENTITY.md", "name");
    f.home(".openclaw/workspace/other/sub/MEMORY.md", "private");
    let hook = |enabled: &str| {
        format!(
            "{{hooks:{{internal:{{entries:{{'bootstrap-extra-files':\
             {{{enabled}paths:['team/AGENTS.md','team/NOTES.md','../x/AGENTS.md','*/SOUL.md','**/{{AGENTS,IDENTITY,MEMORY}}.md']}}}}}}}}}}"
        )
    };
    let c = with_config(&f, &hook(""));
    let team = "~/.openclaw/workspace/team/AGENTS.md";
    assert_eq!(
        paths(&c),
        [
            CONFIG,
            team,
            "~/.openclaw/workspace/other/SOUL.md",
            "~/.openclaw/workspace/team/SOUL.md",
            "~/.openclaw/workspace/other/sub/IDENTITY.md"
        ]
    );
    assert_eq!(
        result(&c, team, "AGENTS.md"),
        ("Selected", "Declared here", Some(CONFIG))
    );
    let c = with_config(&f, &hook("enabled:false,"));
    assert_eq!(paths(&c), [CONFIG]);
}

#[test]
fn bootstrap_budget_uses_utf16_and_stops_below_sixty_four() {
    let f = Fixture::new();
    f.home(
        ".openclaw/workspace/AGENTS.md",
        &format!("{}  \n", "😀".repeat(45)),
    );
    f.home(".openclaw/workspace/SOUL.md", "be kind");
    for (total, expected) in [(100, "Disabled"), (153, "Disabled"), (154, "Selected")] {
        let c = with_config(
            &f,
            &format!("{{agents:{{defaults:{{bootstrapTotalMaxChars:{total}}}}}}}"),
        );
        assert_eq!(
            result(&c, "~/.openclaw/workspace/AGENTS.md", "AGENTS.md"),
            HERE
        );
        assert_eq!(
            result(&c, "~/.openclaw/workspace/SOUL.md", "SOUL.md").0,
            expected
        );
    }
}

#[test]
fn bootstrap_missing_markers_and_agent_limits_use_the_same_budget() {
    let f = Fixture::new();
    f.home(".openclaw/workspace/SOUL.md", &"a".repeat(90));
    let missing = format!(
        "[MISSING] Expected at: {}",
        f.path(".openclaw/workspace/AGENTS.md").display()
    )
    .encode_utf16()
    .count();
    for (left, expected) in [
        (63, "Disabled / Over limit"),
        (64, "Selected / Truncated"),
        (90, "Selected / Declared here"),
    ] {
        let total = missing + left;
        let c = with_config(
            &f,
            &format!(
                "{{agents:{{defaults:{{bootstrapTotalMaxChars:2000}},entries:{{main:{{bootstrapTotalMaxChars:{total}}}}}}}}}"
            ),
        );
        assert_eq!(
            state(&c, "~/.openclaw/workspace/SOUL.md", "SOUL.md"),
            expected
        );
    }
}

#[test]
fn shared_workspace_with_different_bootstrap_budgets_is_uncertain() {
    let f = Fixture::new();
    f.home("team/AGENTS.md", "text");
    let c = with_config(
        &f,
        "{agents:{ownership:'explicit',entries:{a:{workspace:'~/team',bootstrapTotalMaxChars:63},b:{workspace:'~/team'}}}}",
    );
    assert_eq!(result(&c, "~/team/AGENTS.md", "AGENTS.md").0, "Unconfirmed");
}
