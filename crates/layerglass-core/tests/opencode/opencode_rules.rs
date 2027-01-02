//! Tests load order, duplicate names, and ignore rules in OpenCode 2.x. See `src/tools/opencode/`
//! for links to the official source code.

use crate::fixtures::Fixture;
use crate::reported::{Reported, declaration, read};
use layerglass_core::model::declaration::{Content, Reason, State};
use layerglass_core::{PreviewDirectory, model::Declaration};

/// The global configuration directory.
const GLOBAL: &str = "~/.config/opencode";

fn personal(f: &Fixture) -> Reported {
    read(f, "OpenCode", None)
}

/// Opens `repo` as the current project.
fn project(f: &Fixture) -> Reported {
    let grant = PreviewDirectory::open(&f.path("repo"), &f.roots).unwrap();
    read(f, "OpenCode", Some(&grant))
}

fn fact<'a>(c: &'a Reported, path: &str, name: &str) -> &'a Declaration {
    let file = c
        .files
        .iter()
        .find(|file| file.path == path)
        .unwrap_or_else(|| panic!("no entry for {path}"));
    let item = c.entries(file).find(|item| item.name == name);
    declaration(item.unwrap_or_else(|| panic!("no {name} in {path}")))
}

fn result<'a>(c: &'a Reported, path: &str, name: &str) -> (&'a str, &'a str, Option<&'a str>) {
    c.result(fact(c, path, name))
}

#[test]
fn skills_are_identified_by_folder_or_file_name() {
    let f = Fixture::new();
    f.home(
        ".config/opencode/skills/review/SKILL.md",
        "---\nname: Shown Name\n---\nbody",
    );
    f.home(".config/opencode/skills/notes.md", "flat skill");
    f.home(".config/opencode/skill/single/SKILL.md", "body");
    f.home(".config/opencode/skills/a/b/c/d/e/f/SKILL.md", "depth six");
    // OpenCode skips all the following files.
    for ignored in [
        "skills/review/nested/SKILL.md",
        "skills/a/readme.md",
        "skills/b/b/c/d/e/f/g/SKILL.md",
        "skills/.trash/old/SKILL.md",
        "skills/venv/pkg/SKILL.md",
    ] {
        f.home(&format!(".config/opencode/{ignored}"), "ignored");
    }
    let c = personal(&f);
    assert!(!c.incomplete);
    let mut names: Vec<_> = c.listed("Skills").iter().map(|(_, name)| *name).collect();
    names.sort_unstable();
    assert_eq!(names, ["f", "notes", "review", "single"]);
}

#[test]
fn later_skill_sources_replace_the_same_folder_name() {
    let f = Fixture::new();
    // Even with different names in front matter, matching directory names identify the same skill.
    let sources = [
        ".claude/skills/lint/SKILL.md",
        "repo/.claude/skills/lint/SKILL.md",
        ".agents/skills/lint/SKILL.md",
        "repo/.agents/skills/lint/SKILL.md",
        ".config/opencode/skill/lint/SKILL.md",
        ".config/opencode/skills/lint/SKILL.md",
        ".opencode/skills/lint/SKILL.md",
        "repo/.opencode/skills/lint/SKILL.md",
    ];
    for (n, path) in sources.iter().enumerate() {
        f.home(path, &format!("---\nname: other-{n}\n---\nbody"));
    }
    let c = project(&f);
    let last = "~/repo/.opencode/skills/lint/SKILL.md";
    for path in &sources[..sources.len() - 1] {
        assert_eq!(
            result(&c, &format!("~/{path}"), "lint"),
            ("Overridden", "Higher priority", Some(last)),
            "{path}"
        );
    }
    assert_eq!(fact(&c, last, "lint").state, State::Selected);
}

#[test]
fn each_skill_source_wins_only_over_earlier_ones() {
    // Remove higher-priority sources one at a time. The next layer should take precedence each
    // time.
    let order = [
        ".claude/skills/x/SKILL.md",
        ".agents/skills/x/SKILL.md",
        ".config/opencode/skill/x/SKILL.md",
        ".config/opencode/skills/x/SKILL.md",
    ];
    for count in 1..=order.len() {
        let f = Fixture::new();
        for path in &order[..count] {
            f.home(path, "body");
        }
        let c = personal(&f);
        let top = format!("~/{}", order[count - 1]);
        assert_eq!(fact(&c, &top, "x").state, State::Selected);
        let selected = c
            .items
            .iter()
            .filter(|i| declaration(i).state == State::Selected);
        assert_eq!(selected.count(), 1);
    }
}

#[test]
fn skills_that_cannot_load_do_not_replace_others() {
    let f = Fixture::new();
    f.home(".agents/skills/lint/SKILL.md", "works");
    f.home(".config/opencode/skills/lint/SKILL.md", "");
    f.home(
        "repo/.opencode/skills/lint/SKILL.md",
        "---\ndescription: [not, text]\n---\n",
    );
    let c = project(&f);
    assert_eq!(
        result(&c, "~/.agents/skills/lint/SKILL.md", "lint"),
        ("Selected", "Declared here", None)
    );
    for path in [
        "~/.config/opencode/skills/lint/SKILL.md",
        "~/repo/.opencode/skills/lint/SKILL.md",
    ] {
        assert_eq!(
            result(&c, path, "lint"),
            ("Invalid", "Invalid declaration", None)
        );
    }
}

#[test]
fn an_unparsed_header_leaves_the_lower_skill_unconfirmed() {
    let f = Fixture::new();
    f.home(".agents/skills/lint/SKILL.md", "works");
    f.home(".agents/skills/other/SKILL.md", "works");
    let broken = "~/.config/opencode/skills/lint/SKILL.md";
    f.home(
        ".config/opencode/skills/lint/SKILL.md",
        "---\ndescription: \"open\nname: [\n---\nbody",
    );
    let c = personal(&f);
    assert_eq!(
        result(&c, broken, "lint"),
        ("Unconfirmed", "Unsupported format", None)
    );
    assert_eq!(
        result(&c, "~/.agents/skills/lint/SKILL.md", "lint"),
        ("Unconfirmed", "Incomplete source", Some(broken))
    );
    assert_eq!(
        fact(&c, "~/.agents/skills/other/SKILL.md", "other").state,
        State::Selected
    );
}

#[test]
fn declared_skill_folders_load_last_and_stay_inside_the_granted_folders() {
    let f = Fixture::new();
    f.home("repo/.opencode/skills/lint/SKILL.md", "project");
    f.home("repo/team/lint/SKILL.md", "declared");
    f.home("shared-skills/extra/SKILL.md", "declared at home");
    f.home(".ssh/skills/key/SKILL.md", "private");
    f.home(
        "repo/opencode.json",
        r#"{"skills":["team","~/shared-skills","~/.ssh/skills","https://example.org/index.json"]}"#,
    );
    let c = project(&f);
    let declared = "~/repo/team/lint/SKILL.md";
    assert_eq!(fact(&c, declared, "lint").state, State::Selected);
    assert_eq!(
        result(&c, "~/repo/.opencode/skills/lint/SKILL.md", "lint"),
        ("Overridden", "Higher priority", Some(declared))
    );
    assert_eq!(
        fact(&c, "~/shared-skills/extra/SKILL.md", "extra").state,
        State::Selected
    );
    assert!(c.files.iter().all(|file| !file.path.contains(".ssh")));
    let settings = c
        .files
        .iter()
        .find(|file| file.path == "~/repo/opencode.json")
        .unwrap();
    let states: Vec<_> = c
        .entries(settings)
        .map(|item| {
            (
                declaration(item).state.key(),
                declaration(item).reason.key(),
            )
        })
        .collect();
    assert_eq!(
        states,
        [
            ("Selected", "Declared here"),
            ("Selected", "Declared here"),
            ("Unconfirmed", "Outside scope"),
            ("Unconfirmed", "Runtime required"),
        ]
    );
}

#[test]
fn older_skill_lists_use_paths_and_relative_folders_need_a_project() {
    let f = Fixture::new();
    f.home(
        ".config/opencode/opencode.json",
        r#"{"skills":{"paths":["team"],"urls":[]}}"#,
    );
    f.home("repo/team/lint/SKILL.md", "declared");
    let settings = format!("{GLOBAL}/opencode.json");
    let c = personal(&f);
    assert_eq!(
        result(&c, &settings, "team"),
        ("Unconfirmed", "Entry point required", None)
    );
    let c = project(&f);
    assert_eq!(fact(&c, &settings, "team").state, State::Selected);
    assert_eq!(
        fact(&c, "~/repo/team/lint/SKILL.md", "lint").state,
        State::Selected
    );
}

#[test]
fn commands_use_relative_paths_and_replace_whole_declarations() {
    let f = Fixture::new();
    f.home(".config/opencode/command/team/review.md", "older");
    f.home(".config/opencode/commands/team/review.md", "newer");
    f.home(".config/opencode/commands/.hidden.md", "hidden files load");
    f.home(".config/opencode/commands/empty.md", "");
    f.home(
        ".config/opencode/opencode.json",
        r#"{"commands":{"team/review":{"template":"settings load before files"}}}"#,
    );
    let c = personal(&f);
    let winner = format!("{GLOBAL}/commands/team/review.md");
    assert_eq!(fact(&c, &winner, "team/review").state, State::Selected);
    for lower in ["command/team/review.md", "opencode.json"] {
        assert_eq!(
            result(&c, &format!("{GLOBAL}/{lower}"), "team/review"),
            ("Overridden", "Higher priority", Some(winner.as_str()))
        );
    }
    for (file, name) in [(".hidden.md", ".hidden"), ("empty.md", "empty")] {
        let path = format!("{GLOBAL}/commands/{file}");
        assert_eq!(fact(&c, &path, name).state, State::Selected);
    }
}

#[test]
fn invalid_commands_are_dropped_one_by_one() {
    let f = Fixture::new();
    f.home(".config/opencode/commands/ship.md", "lower");
    f.home(
        "repo/opencode.json",
        r#"{
          "command":{"ship":{"description":"no template"},"both":{"template":"older"}},
          "commands":{"both":{"template":"newer"}}
        }"#,
    );
    let c = project(&f);
    let settings = "~/repo/opencode.json";
    assert_eq!(
        result(&c, settings, "ship"),
        ("Invalid", "Invalid declaration", None)
    );
    assert_eq!(
        result(&c, &format!("{GLOBAL}/commands/ship.md"), "ship"),
        ("Selected", "Declared here", None)
    );
    let both: Vec<_> = c
        .items
        .iter()
        .filter(|item| item.name == "both")
        .map(|item| declaration(item).state.key())
        .collect();
    assert_eq!(both, ["Overridden", "Selected"]);
}

#[test]
fn agents_merge_by_field_until_one_source_disables_them() {
    let f = Fixture::new();
    f.home(
        ".config/opencode/opencode.json",
        r#"{"agent":{"reviewer":{"model":"example/small"},"gone":{"prompt":"x"}}}"#,
    );
    f.home(
        ".config/opencode/agents/any-file.md",
        "---\nname: reviewer\ndescription: Reviews\n---\nprompt",
    );
    f.home("repo/.opencode/agents/reviewer.md", "project prompt");
    f.home(
        "repo/opencode.json",
        r#"{"agents":{"gone":{"disabled":true}}}"#,
    );
    let c = project(&f);
    let settings = format!("{GLOBAL}/opencode.json");
    let file = format!("{GLOBAL}/agents/any-file.md");
    let last = "~/repo/.opencode/agents/reviewer.md";
    assert_eq!(
        result(&c, &settings, "reviewer"),
        ("Selected", "Merged", Some(file.as_str()))
    );
    assert_eq!(
        result(&c, &file, "reviewer"),
        ("Selected", "Merged", Some(last))
    );
    assert_eq!(
        result(&c, last, "reviewer"),
        ("Selected", "Merged", Some(file.as_str()))
    );
    assert_eq!(
        result(&c, "~/repo/opencode.json", "gone"),
        ("Disabled", "Declared here", Some(settings.as_str()))
    );
    assert_eq!(
        result(&c, &settings, "gone"),
        (
            "Overridden",
            "Higher priority",
            Some("~/repo/opencode.json")
        )
    );
}

#[test]
fn a_disabled_agent_can_be_declared_again() {
    let f = Fixture::new();
    f.home(".config/opencode/agents/plan.md", "first");
    f.home(
        "repo/opencode.json",
        r#"{"agents":{"plan":{"disabled":true}}}"#,
    );
    f.home("repo/.opencode/agents/plan.md", "again");
    let c = project(&f);
    let again = "~/repo/.opencode/agents/plan.md";
    assert_eq!(
        result(&c, again, "plan"),
        ("Selected", "Declared here", Some("~/repo/opencode.json"))
    );
    assert_eq!(
        result(&c, "~/repo/opencode.json", "plan"),
        ("Overridden", "Higher priority", Some(again))
    );
    assert_eq!(
        result(&c, &format!("{GLOBAL}/agents/plan.md"), "plan"),
        (
            "Overridden",
            "Higher priority",
            Some("~/repo/opencode.json")
        )
    );
}

#[test]
fn agent_files_follow_the_switch_of_their_own_format() {
    let f = Fixture::new();
    for (name, header) in [
        ("old", "disable: true\ntemperature: 0.1"),
        ("new", "disabled: true"),
        // A new field selects the new format, so the old switch has no effect.
        ("mixed", "disable: true\nsystem: text"),
        ("wrong", "disabled: maybe"),
    ] {
        f.home(
            &format!(".config/opencode/agents/{name}.md"),
            &format!("---\n{header}\n---\nbody"),
        );
    }
    f.home(".config/opencode/modes/deep.md", "primary agent");
    f.home(".config/opencode/modes/nested/skipped.md", "not loaded");
    let c = personal(&f);
    let state = |name: &str| {
        fact(&c, &format!("{GLOBAL}/agents/{name}.md"), name)
            .state
            .key()
    };
    assert_eq!(state("old"), "Disabled");
    assert_eq!(state("new"), "Disabled");
    assert_eq!(state("mixed"), "Selected");
    assert_eq!(state("wrong"), "Invalid");
    assert_eq!(
        fact(&c, &format!("{GLOBAL}/modes/deep.md"), "deep").state,
        State::Selected
    );
    assert!(c.files.iter().all(|file| !file.path.contains("skipped")));
}

#[test]
fn malformed_settings_are_skipped_but_unfinished_variables_are_not() {
    let f = Fixture::new();
    f.home(
        ".config/opencode/opencode.json",
        r#"{"shell":"demo","mcp":{"docs":{"type":"local","command":["demo"]}}}"#,
    );
    f.home(".config/opencode/commands/ship.md", "body");
    f.home("repo/opencode.json", "{");
    let c = project(&f);
    assert_eq!(
        result(&c, "~/repo/opencode.json", "opencode.json"),
        ("Invalid", "Malformed file", None)
    );
    let settings = format!("{GLOBAL}/opencode.json");
    let command = format!("{GLOBAL}/commands/ship.md");
    for (path, name) in [
        (&settings, "shell"),
        (&settings, "docs"),
        (&command, "ship"),
    ] {
        assert_eq!(fact(&c, path, name).state, State::Selected, "{name}");
    }

    f.home("repo/opencode.json", r#"{"snapshots": {env:SNAPSHOTS}}"#);
    let c = project(&f);
    assert_eq!(
        result(&c, "~/repo/opencode.json", "opencode.json"),
        ("Unconfirmed", "Unsupported format", None)
    );
    for (path, name) in [
        (&settings, "shell"),
        (&settings, "docs"),
        (&command, "ship"),
    ] {
        assert_eq!(
            result(&c, path, name),
            (
                "Unconfirmed",
                "Incomplete source",
                Some("~/repo/opencode.json")
            ),
            "{name}"
        );
    }
}

#[test]
fn known_settings_show_their_values_with_secrets_masked() {
    let f = Fixture::new();
    let key = ["sk-ant-api03-", &"a1B2".repeat(12)].concat();
    f.home(
        ".config/opencode/opencode.json",
        &format!(
            r#"{{"model":"team/large","share":"manual","snapshots":true,"username":"{key}",
"agents":{{"title":{{"model":{{"id":"small"}}}}}}}}"#
        ),
    );
    let c = personal(&f);
    let value = |name| {
        let row = fact(&c, "~/.config/opencode/opencode.json", name);
        let Some(Content::Setting(setting)) = &row.content else {
            panic!("{name}")
        };
        assert!(row.value.is_none());
        setting.value.text.as_str()
    };
    assert_eq!(value("model"), "team/large");
    assert_eq!(value("share"), "manual");
    assert_eq!(value("snapshots"), "true");
    assert!(!value("username").contains("a1B2"));
    assert!(c.items.iter().all(|i| i.name != "agents.title.model"));
}

#[test]
fn json_settings_accept_comments_and_drop_only_wrong_values() {
    let f = Fixture::new();
    f.home(
        ".config/opencode/opencode.json",
        "{\n  // Note\n  \"snapshots\": true, \"share\": \"manual\", \"apiKey\": \"secret-value\",\n}",
    );
    f.home(
        "repo/opencode.json",
        r#"{"snapshots":"yes","share":"everyone"}"#,
    );
    let c = project(&f);
    let settings = format!("{GLOBAL}/opencode.json");
    for key in ["snapshots", "share"] {
        let expected = if key == "share" {
            ("Disabled", "Not read", None)
        } else {
            ("Selected", "Declared here", None)
        };
        assert_eq!(result(&c, &settings, key), expected);
        assert_eq!(
            result(&c, "~/repo/opencode.json", key),
            ("Invalid", "Invalid declaration", None)
        );
    }
    let c = personal(&f);
    let file = c.files.iter().find(|file| file.path == settings).unwrap();
    let text = c.scan.read_file(&file.id).unwrap().text;
    assert!(text.contains("// Note") && !text.contains("secret-value"));
}

#[test]
fn servers_use_the_switch_of_their_own_format_and_ignore_extra_fields() {
    let f = Fixture::new();
    f.home(
        ".config/opencode/opencode.json",
        r#"{"mcp":{
          "timeout":{"startup":1000},
          "old":{"type":"local","command":["demo"],"url":"https://example.org","disabled":true},
          "lower":{"type":"local","command":["demo"]},
          "servers":{"new":{"type":"remote","url":"https://example.org","enabled":false}}
        }}"#,
    );
    f.home(
        "repo/opencode.json",
        r#"{"mcp":{"lower":{"enabled":false},"servers":{"new":{"disabled":true}}}}"#,
    );
    let c = project(&f);
    let settings = format!("{GLOBAL}/opencode.json");
    for name in ["old", "lower", "new"] {
        assert_eq!(
            result(&c, &settings, name),
            ("Selected", "Declared here", None),
            "{name}"
        );
    }
    assert!(c.items.iter().all(|item| item.name != "timeout"));
    let project = "~/repo/opencode.json";
    assert_eq!(fact(&c, project, "lower").reason, Reason::NotRead);
    assert_eq!(fact(&c, project, "new").reason, Reason::MissingConnection);
}

#[test]
fn files_only_older_versions_read_depend_on_the_installed_version() {
    for (version, state, reason) in [
        ("1.17.0", "Declared", "Loading not checked"),
        ("2.6.7", "Disabled", "Not read"),
    ] {
        let f = Fixture::new();
        f.system(
            &format!("opt/homebrew/Cellar/opencode/{version}/receipt"),
            "",
        );
        f.home("repo/.opencode/tools/convert.ts", "export default {}");
        f.home("repo/.opencode/tui.json", "{}");
        f.home("repo/opencode.json", r#"{"theme":"dark"}"#);
        f.home(".agents/skills/lint/SKILL.md", "body");
        let c = project(&f);
        for (path, name) in [
            ("~/repo/.opencode/tools/convert.ts", "convert.ts"),
            ("~/repo/.opencode/tui.json", "tui.json"),
        ] {
            assert_eq!(result(&c, path, name), (state, reason, None), "{version}");
        }
        let theme = fact(&c, "~/repo/opencode.json", "theme");
        assert_eq!(theme.reason == Reason::NotRead, version.starts_with('2'));
        // Duplicate name handling in 1.x hasn't been verified. Report only that the file was found.
        let skill = fact(&c, "~/.agents/skills/lint/SKILL.md", "lint");
        assert_eq!(skill.state == State::Declared, version.starts_with('1'));
    }
}

#[test]
fn global_terminal_settings_move_to_one_file() {
    let f = Fixture::new();
    f.home(".config/opencode/tui.json", "{}");
    f.home(".config/opencode/tui.jsonc", "{}");
    let old = format!("{GLOBAL}/tui.json");
    let c = personal(&f);
    assert_eq!(fact(&c, &old, "tui.json").state, State::Declared);
    assert_eq!(
        fact(&c, &format!("{GLOBAL}/tui.jsonc"), "tui.jsonc").reason,
        Reason::NotRead
    );
    f.home(".config/opencode/cli.json", "{}");
    let c = personal(&f);
    assert_eq!(fact(&c, &old, "tui.json").reason, Reason::NotRead);
    assert_eq!(
        fact(&c, &format!("{GLOBAL}/cli.json"), "cli.json").state,
        State::Declared
    );
}

#[test]
fn plugins_list_scripts_and_folders_once() {
    let f = Fixture::new();
    for file in [
        "notify.ts",
        "packed/package.json",
        "packed/index.ts",
        "plain/server.ts",
        "plain/index.ts",
        "simple/index.js",
        "simple/lib/helper.ts",
        "notes.md",
    ] {
        f.home(&format!("repo/.opencode/plugins/{file}"), "{}");
    }
    let c = project(&f);
    let mut found = c.listed("Plugins");
    found.sort_unstable();
    assert_eq!(
        found,
        [
            ("~/repo/.opencode/plugins/notify.ts", "notify.ts"),
            ("~/repo/.opencode/plugins/packed/package.json", "packed"),
            ("~/repo/.opencode/plugins/plain/server.ts", "plain"),
            ("~/repo/.opencode/plugins/simple/index.js", "simple"),
        ]
    );
}

#[test]
fn oversized_instructions_fall_back_to_the_next_file() {
    let f = Fixture::new();
    let limit = 512 * 1024;
    f.home("repo/AGENTS.md", &"x".repeat(limit + 1));
    f.home("repo/CLAUDE.md", "fallback");
    f.home(".config/opencode/AGENTS.md", &"x".repeat(limit));
    f.home(".claude/CLAUDE.md", "not needed");
    let c = project(&f);
    assert_eq!(
        result(&c, "~/repo/AGENTS.md", "AGENTS.md"),
        ("Disabled", "Too large", None)
    );
    assert_eq!(
        fact(&c, "~/repo/CLAUDE.md", "CLAUDE.md").state,
        State::Selected
    );
    assert_eq!(
        fact(&c, &format!("{GLOBAL}/AGENTS.md"), "AGENTS.md").state,
        State::Selected
    );
    assert_eq!(
        fact(&c, "~/.claude/CLAUDE.md", "CLAUDE.md").state,
        State::Overridden
    );
}

#[test]
fn a_blocked_instruction_file_leaves_its_fallback_unconfirmed() {
    let f = Fixture::new();
    f.link(&f.home("outside/guide.md", "guide"), "repo/AGENTS.md");
    f.home("repo/CLAUDE.md", "fallback");
    let c = project(&f);
    assert_eq!(
        result(&c, "~/repo/CLAUDE.md", "CLAUDE.md"),
        ("Unconfirmed", "Incomplete source", Some("~/repo/AGENTS.md"))
    );
    // Treat a broken symbolic link as a missing file.
    let f = Fixture::new();
    f.link(&f.path("missing.md"), "repo/AGENTS.md");
    f.home("repo/CLAUDE.md", "fallback");
    let c = project(&f);
    assert_eq!(
        fact(&c, "~/repo/CLAUDE.md", "CLAUDE.md").state,
        State::Selected
    );
}

#[test]
fn instruction_patterns_include_hidden_folders_and_links_inside_the_project() {
    let f = Fixture::new();
    f.home(".cursor/rules/outside.md", "another folder");
    f.home("repo/.cursor/rules/style.md", "style");
    let shared = f.home("repo/shared/base.md", "base");
    f.link(&shared, "repo/.cursor/rules/base.md");
    f.link(
        &f.path(".cursor/rules/outside.md"),
        "repo/.cursor/rules/outside.md",
    );
    f.home(
        "repo/opencode.json",
        r#"{"instructions":[".cursor/rules/*.md"]}"#,
    );
    let c = project(&f);
    // A link pointing outside the project isn't registered, and the scan is marked incomplete.
    assert!(c.incomplete);
    assert_eq!(
        c.listed("Instructions"),
        [
            ("~/repo/.cursor/rules/base.md", "base.md"),
            ("~/repo/.cursor/rules/style.md", "style.md"),
        ]
    );
}

#[test]
fn a_project_outside_home_reads_instructions_up_to_its_repository() {
    for (marker, expected) in [(".hg", 2), ("unrelated", 1)] {
        let f = Fixture::new();
        f.system(&format!("work/{marker}/store"), "");
        f.system("AGENTS.md", "above the repository");
        f.system("work/AGENTS.md", "repository root");
        f.system("work/app/AGENTS.md", "project");
        let dir = f.roots.system.join("work/app");
        let grant = PreviewDirectory::open(&dir, &f.roots).unwrap();
        let c = read(&f, "OpenCode", Some(&grant));
        assert_eq!(c.listed("Instructions").len(), expected, "{marker}");
    }
}

#[test]
fn global_folders_are_not_loaded_again_as_project_folders() {
    let f = Fixture::new();
    f.home(".claude/skills/one/SKILL.md", "body");
    f.home(".agents/skills/two/SKILL.md", "body");
    f.home(".config/opencode/AGENTS.md", "global");
    f.home(".config/opencode/opencode.json", r#"{"username":"demo"}"#);
    f.home(".config/opencode/sub/keep.txt", "");
    let grant = PreviewDirectory::open(&f.path(".config/opencode/sub"), &f.roots).unwrap();
    let c = read(&f, "OpenCode", Some(&grant));
    let mut paths: Vec<_> = c.files.iter().map(|file| file.path.as_str()).collect();
    let count = paths.len();
    paths.sort_unstable();
    paths.dedup();
    assert_eq!(paths.len(), count);
    assert_eq!(count, 4);
}

#[test]
fn global_instructions_reach_named_home_folders_but_project_ones_do_not() {
    let f = Fixture::new();
    for path in [
        "notes/a.md",
        "notes/b.md",
        ".secret/c.md",
        "top.md",
        "repo/d.md",
    ] {
        f.home(path, "text");
    }
    f.home("repo/.git/HEAD", "ref: refs/heads/main\n");
    let settings = ".config/opencode/opencode.json";
    let shown = |c: &Reported| -> Vec<String> {
        let mut paths: Vec<_> = c
            .files
            .iter()
            .filter(|file| file.path.ends_with(".md"))
            .map(|file| file.path.clone())
            .collect();
        paths.sort();
        paths
    };
    let reason = |c: &Reported, path: &str| {
        let file = c.files.iter().find(|file| file.path == path).unwrap();
        let item = c
            .entries(file)
            .find(|item| declaration(item).category.key() == "Instructions");
        item.map(|item| declaration(item).reason)
    };
    let global = format!("{GLOBAL}/opencode.json");
    // Expand `~/` paths to specific files and globs under `~/notes`. Skip hidden directories, globs
    // spanning the whole home folder, relative paths, and URLs.
    for (entry, files, expected) in [
        ("~/notes/*.md", vec!["~/notes/a.md", "~/notes/b.md"], None),
        ("~/top.md", vec!["~/top.md"], None),
        ("~/.secret/c.md", vec![], Some(Reason::OutsideScope)),
        ("~/**/*.md", vec![], Some(Reason::OutsideScope)),
        ("notes/a.md", vec![], Some(Reason::EntryPointRequired)),
        (
            "https://example.invalid/a.md",
            vec![],
            Some(Reason::RuntimeRequired),
        ),
    ] {
        f.home(settings, &format!(r#"{{"instructions":["{entry}"]}}"#));
        let c = read(&f, "OpenCode", None);
        assert_eq!(shown(&c), files, "{entry}");
        assert_eq!(reason(&c, &global), expected, "{entry}");
    }
    f.home(settings, "{}");
    f.home("repo/opencode.json", r#"{"instructions":["~/notes/a.md"]}"#);
    let grant = PreviewDirectory::open(&f.path("repo"), &f.roots).unwrap();
    let c = read(&f, "OpenCode", Some(&grant));
    assert_eq!(shown(&c), Vec::<String>::new());
    assert_eq!(
        reason(&c, "~/repo/opencode.json"),
        Some(Reason::OutsideScope)
    );
}

#[path = "opencode_rules/settings.rs"]
mod settings;

#[path = "opencode_rules/terminal.rs"]
mod terminal;
