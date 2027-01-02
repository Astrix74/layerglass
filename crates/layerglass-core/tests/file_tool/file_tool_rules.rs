//! Checks the rules shared by tools that register configuration by file and basic precedence in
//! OpenCode and ZCode. Commands and addresses appear only as file contents. The tests never run the
//! commands or contact the addresses.
use crate::reported::{Reported, declaration, read, related};

use crate::fixtures::Fixture;
use layerglass_core::model::declaration::{Category, Content, Reason, State};
use layerglass_core::{
    PreviewDirectory,
    model::{Declaration, FileMeta, Item},
};

fn project(f: &Fixture, tool: &str) -> Reported {
    let p = PreviewDirectory::open(&f.path("repo"), &f.roots).unwrap();
    read(f, tool, Some(&p))
}

fn file<'a>(catalog: &'a Reported, path: &str) -> &'a FileMeta {
    catalog
        .files
        .iter()
        .find(|r| r.path == path)
        .unwrap_or_else(|| panic!("missing {path}"))
}

fn entry<'a>(c: &'a Reported, path: &str, key: &str) -> &'a Item {
    c.entries(file(c, path))
        .find(|i| i.name == key)
        .unwrap_or_else(|| panic!("missing {key} in {path}"))
}

fn fact<'a>(c: &'a Reported, path: &str, key: &str) -> &'a Declaration {
    declaration(entry(c, path, key))
}

fn line(i: &Item) -> Option<u32> {
    i.lines.as_ref().map(|l| l.from)
}

fn instruction_paths(c: &Reported) -> Vec<&str> {
    c.items
        .iter()
        .filter(|i| {
            declaration(i).category == Category::Instructions
                && declaration(i).state == State::Selected
        })
        .map(|i| {
            c.files
                .iter()
                .find(|f| f.id == i.file)
                .unwrap()
                .path
                .as_str()
        })
        .collect()
}
#[test]
fn zcode_compatibility_is_per_scope_and_personal_servers_take_priority() {
    let f = Fixture::new();
    f.home(
        ".zcode/cli/config.json",
        r#"{"mcp":{"servers":{"docs":{"command":"user"}}}}"#,
    );
    f.home(
        ".agents/mcp.json",
        r#"{"mcpServers":{"other":{"command":"ignored"}}}"#,
    );
    f.home("repo/.zcode/config.json", r#"{"mcp":{"servers":{}}}"#);
    f.home("repo/.agents/mcp.json",r#"{"mcpServers":{"docs":{"command":"project"},"new":{"command":"new"},"off":{"command":"off","enabled":false}}}"#);
    let c = project(&f, "ZCode");
    assert_eq!(
        fact(&c, "~/.agents/mcp.json", "mcp.json").reason,
        Reason::IgnoredCompatibilityFile
    );
    let project = "~/repo/.agents/mcp.json";
    let personal = "~/.zcode/cli/config.json";
    assert_eq!(fact(&c, personal, "docs").state, State::Selected);
    let docs = fact(&c, project, "docs");
    assert_eq!(docs.state, State::Overridden);
    assert_eq!(docs.reason, Reason::HigherPriority);
    assert_eq!(related(docs), Some(file(&c, personal).id.as_str()));
    assert_eq!(fact(&c, project, "new").reason, Reason::TrustRequired);
    assert_eq!(fact(&c, project, "off").state, State::Disabled);
}

#[test]
fn zcode_appends_project_guidance_without_resolving_child_guidance_or_imports() {
    let f = Fixture::new();
    f.home(".zcode/AGENTS.md", "personal");
    f.home("repo/AGENTS.md", "@extra.md");
    f.home("repo/extra.md", "private");
    f.home("repo/sub/AGENTS.md", "not used");
    let c = project(&f, "ZCode");
    assert_eq!(c.files.len(), 2);
    assert_eq!(
        instruction_paths(&c),
        ["~/.zcode/AGENTS.md", "~/repo/AGENTS.md"]
    );
}

#[test]
fn opencode_v2_replaces_the_entire_server_and_never_inherits_missing_connection_fields() {
    let f = Fixture::new();
    f.home(".config/opencode/opencode.json",r#"{"mcp":{"servers":{"docs":{"type":"local","command":["demo"]},"wiki":{"type":"remote","url":"https://example.org"}}}}"#);
    f.home(
        "repo/opencode.jsonc",
        r#"{
      // location includes the comment
      "mcp":{"servers":{
         "docs":{"disabled":true,"type":"local","command":["demo"]},
         "wiki":{"disabled":true},
      }}
    }"#,
    );
    let c = project(&f, "OpenCode");
    let path = "~/repo/opencode.jsonc";
    assert_eq!(fact(&c, path, "docs").state, State::Disabled);
    assert_eq!(line(entry(&c, path, "docs")), Some(4));
    assert_eq!(
        related(fact(&c, path, "docs")),
        Some(c.files[0].id.as_str())
    );
    assert_eq!(fact(&c, path, "wiki").state, State::Invalid);
    assert_eq!(fact(&c, path, "wiki").reason, Reason::MissingConnection);
}

#[test]
fn opencode_legacy_switches_and_modern_switches_have_inverse_polarity() {
    let f = Fixture::new();
    f.home(
        ".config/opencode/opencode.json",
        r#"{"mcp":{"legacy":{"type":"local","command":["demo"],"enabled":false}}}"#,
    );
    f.home("repo/opencode.json",r#"{"mcp":{"servers":{"new":{"type":"remote","url":"https://example.org","disabled":false}}}}"#);
    let c = project(&f, "OpenCode");
    assert_eq!(
        fact(&c, "~/.config/opencode/opencode.json", "legacy").state,
        State::Disabled
    );
    assert_eq!(
        fact(&c, "~/repo/opencode.json", "new").state,
        State::Selected
    );
}

#[test]
fn opencode_globs_keep_their_order_and_do_not_walk_links() {
    let f = Fixture::new();
    f.home(
        "repo/opencode.json",
        r#"{"instructions":["docs/**/*.md","https://example.org/a.md"]}"#,
    );
    f.home("repo/AGENTS.md", "guide");
    f.home("repo/docs/style.md", "style");
    f.home("repo/docs/nested/testing.md", "testing");
    f.home("repo/docs/.ssh/private.md", "private");
    f.home("outside/unrelated.md", "private");
    f.link(&f.path("outside"), "repo/docs/redirection");
    let c = project(&f, "OpenCode");
    assert!(c.incomplete);
    assert_eq!(
        instruction_paths(&c),
        [
            "~/repo/AGENTS.md",
            "~/repo/docs/nested/testing.md",
            "~/repo/docs/style.md"
        ]
    );
    assert_eq!(c.files.len(), 4);
    assert_eq!(
        fact(&c, "~/repo/opencode.json", "https://example.org/a.md").reason,
        Reason::RuntimeRequired
    );
}

#[test]
fn opencode_v2_wins_within_a_mixed_file_even_when_v1_is_written_last() {
    let f = Fixture::new();
    f.home(
        "repo/opencode.json",
        r#"{
        "mcp":{
            "servers":{"docs":{"type":"remote","url":"https://example.org","disabled":true}},
            "docs":{"type":"local","command":["demo"],"enabled":true},
            "keep":{"type":"local","command":["demo"],"enabled":true}
        }
    }"#,
    );
    let c = project(&f, "OpenCode");
    let facts = c.entries(&c.files[0]).collect::<Vec<_>>();
    let docs = facts
        .iter()
        .filter(|f| f.name == "docs")
        .collect::<Vec<_>>();
    assert_eq!(docs.len(), 2);
    assert_eq!(declaration(docs[0]).state, State::Overridden);
    assert_eq!(line(docs[0]), Some(4));
    assert_eq!(declaration(docs[1]).state, State::Disabled);
    assert_eq!(line(docs[1]), Some(3));
    assert_eq!(
        fact(&c, "~/repo/opencode.json", "keep").state,
        State::Selected
    );
    assert!(facts.iter().all(|f| f.name != "servers"));
}

#[test]
fn unreadable_higher_source_does_not_promote_a_lower_server_to_selected() {
    let f = Fixture::new();
    f.home(
        ".config/opencode/opencode.json",
        r#"{"model":"demo","mcp":{"servers":{"docs":{"type":"local","command":["demo"]}}}}"#,
    );
    // A syntax error stops startup in 1.x, so even lower-layer results are uncertain.
    f.system("opt/homebrew/Cellar/opencode/1.17.0/receipt", "");
    f.home("repo/opencode.json", "{");
    let c = project(&f, "OpenCode");
    assert!(c.incomplete);
    for key in ["model", "docs"] {
        assert_eq!(
            fact(&c, "~/.config/opencode/opencode.json", key).state,
            State::Unconfirmed
        );
    }
    assert_eq!(
        fact(&c, "~/repo/opencode.json", "opencode.json").reason,
        Reason::Malformed
    );
}

#[test]
fn declarations_are_bounded_and_partial_results_remain_uncertain() {
    let f = Fixture::new();
    let body = (0..4200)
        .map(|n| format!(r#""s{n}":{{"command":"fake"}}"#))
        .collect::<Vec<_>>()
        .join(",");
    f.home(
        ".kimi-code/mcp.json",
        &format!(r#"{{"mcpServers":{{{body}}}}}"#),
    );
    let c = read(&f, "Kimi Code", None);
    assert!(c.incomplete);
    assert_eq!(c.entries(&c.files[0]).count(), 4096);
    assert!(
        c.entries(&c.files[0])
            .all(|i| declaration(i).state == State::Unconfirmed)
    );
}

#[test]
fn neither_server_names_nor_field_values_expose_credentials_in_the_catalog() {
    let f = Fixture::new();
    f.home(".openclaw/openclaw.json",r#"{mcp:{servers:{
        'sk-fake012345678901234567890':{command:'untrusted-action'},
        'https://user:private@example.org/':{url:'https://service/',headers:{Authorization:'private'}}
    }}}"#);
    let c = read(&f, "OpenClaw", None);
    assert!(c.entries(&c.files[0]).next().is_some());
    let output = format!("{:?}", c.scan.report().clone());
    assert!(output.contains("untrusted-action") && output.contains("https://service/"));
    for keyword in ["sk-fake", "private"] {
        assert!(!output.contains(keyword));
    }
}

#[test]
fn opencode_native_keys_and_migrated_keys_refer_to_the_same_setting() {
    let f = Fixture::new();
    f.home(
        ".config/opencode/opencode.json",
        r#"{"snapshot":true,"small_model":"p/old","autoupdate":true}"#,
    );
    f.home(
        "repo/opencode.json",
        r#"{"snapshots":false,"update":"notify","agents":{"title":{"model":"p/new"}}}"#,
    );
    let c = project(&f, "OpenCode");
    for key in ["small_model", "snapshot"] {
        let prior = fact(&c, "~/.config/opencode/opencode.json", key);
        assert_eq!(prior.state, State::Overridden);
        assert_eq!(related(prior), Some(c.files[1].id.as_str()));
    }
    assert_eq!(
        fact(&c, "~/repo/opencode.json", "update").reason,
        Reason::NotRead
    );
    let snapshots = fact(&c, "~/repo/opencode.json", "snapshots");
    let Some(Content::Setting(setting)) = &snapshots.content else {
        panic!("snapshots")
    };
    assert!(snapshots.value.is_none());
    assert_eq!(setting.value.text, "false");
    assert_eq!(
        fact(&c, "~/repo/opencode.json", "title").state,
        State::Selected
    );
}

#[test]
fn broken_lower_layer_does_not_displace_complete_higher_declarations() {
    let f = Fixture::new();
    f.home(".config/opencode/opencode.json", "{");
    f.home(
        "repo/opencode.json",
        r#"{"model":"p/demo","mcp":{"servers":{"docs":{"type":"local","command":["demo"]}}}}"#,
    );
    let c = project(&f, "OpenCode");
    for key in ["model", "docs"] {
        assert_eq!(fact(&c, "~/repo/opencode.json", key).state, State::Selected);
    }
}

#[test]
fn personal_links_do_not_expand_home_loops_credentials_or_private_targets() {
    let f = Fixture::new();
    let target = f.home("shared/guide.md", "guide");
    f.link(&target, ".kimi-code/AGENTS.md");
    f.link(&f.path(""), ".kimi-code/skills/home");
    f.link(&f.path(".kimi-code/skills"), ".kimi-code/skills/loop");
    for dir in ["credentials", ".ssh", "sessions"] {
        let private = f.home(&format!("{dir}/SKILL.md"), "private");
        f.link(
            private.parent().unwrap(),
            &format!(".kimi-code/skills/{dir}-link"),
        );
    }
    let c = read(&f, "Kimi Code", None);
    // Kimi follows links to instruction files.
    let guide = file(&c, "~/.kimi-code/AGENTS.md");
    assert_eq!(c.first(guide).state, State::Selected);
    assert_eq!(
        c.scan.read_file(&guide.id).expect("linked guide").text,
        "guide"
    );
    assert!(
        c.files
            .iter()
            .filter(|r| c.first(r).category == Category::Skills)
            .all(|r| c.first(r).problem.is_some() && c.blocked(r))
    );
    assert!(c.incomplete);
}

/// The tools that read skills from a project, with their own folder there.
const IN_PROJECT: [(&str, &str); 4] = [
    ("OpenCode", ".opencode"),
    ("Kimi Code", ".kimi-code"),
    ("ZCode", ".zcode"),
    ("Antigravity CLI", ".agents"),
];

/// A repository that Antigravity CLI trusts. The other tools need no trust to read its skills.
fn repository() -> (Fixture, PreviewDirectory) {
    let f = Fixture::new();
    f.home("repo/.git/HEAD", "");
    f.home(
        ".gemini/antigravity-cli/settings.json",
        r#"{"trustedWorkspaces":["~/repo"]}"#,
    );
    let grant = PreviewDirectory::open(&f.path("repo"), &f.roots).unwrap();
    (f, grant)
}

/// Writes a skill and returns its folder.
fn skill(f: &Fixture, folder: &str) -> std::path::PathBuf {
    let name = folder.rsplit('/').next().unwrap();
    let text = format!("---\nname: {name}\ndescription: Brief\n---\nbody of {name}");
    f.home(&format!("{folder}/SKILL.md"), &text);
    f.path(folder)
}

/// Checks that a linked skill is in use and opens with the text of its target.
fn used(c: &Reported, tool: &str, path: &str) {
    let row = file(c, path);
    assert_eq!(c.first(row).state, State::Selected, "{tool} {path}");
    let text = c.scan.read_file(&row.id).unwrap().text;
    let name = path.rsplit('/').nth(1).unwrap();
    assert!(text.ends_with(&format!("body of {name}")), "{tool} {path}");
}

#[test]
fn project_links_lead_anywhere_in_the_project_but_not_outside() {
    for (tool, dir) in IN_PROJECT {
        let (f, grant) = repository();
        let skills = format!("repo/{dir}/skills");
        f.link(
            &skill(&f, "repo/shared/folder"),
            &format!("{skills}/folder"),
        );
        f.link(
            &skill(&f, "repo/shared/file").join("SKILL.md"),
            &format!("{skills}/file/SKILL.md"),
        );
        f.link(&skill(&f, "elsewhere/other"), &format!("{skills}/other"));
        let c = read(&f, tool, Some(&grant));
        used(&c, tool, &format!("~/{skills}/folder/SKILL.md"));
        used(&c, tool, &format!("~/{skills}/file/SKILL.md"));
        assert!(c.blocked(file(&c, &format!("~/{skills}/other"))), "{tool}");
        assert!(c.incomplete, "{tool}");
    }
}

#[test]
fn a_skills_folder_can_link_to_another_folder_of_the_project() {
    for (tool, dir) in IN_PROJECT {
        let (f, grant) = repository();
        let shared = skill(&f, "repo/shared/demo");
        f.link(shared.parent().unwrap(), &format!("repo/{dir}/skills"));
        let c = read(&f, tool, Some(&grant));
        used(&c, tool, &format!("~/repo/{dir}/skills/demo/SKILL.md"));
        assert!(!c.incomplete, "{tool}");
    }
}

#[test]
fn a_projects_settings_and_declared_folders_follow_links_inside_it() {
    let (f, grant) = repository();
    let settings = f.home(
        "repo/config/opencode.json",
        r#"{"skills":["tools/skills"]}"#,
    );
    f.link(&settings, "repo/.opencode/opencode.json");
    f.link(&skill(&f, "repo/shared/inside"), "repo/tools/skills/inside");
    f.link(&skill(&f, "elsewhere/other"), "repo/tools/skills/other");
    let c = read(&f, "OpenCode", Some(&grant));
    used(&c, "OpenCode", "~/repo/tools/skills/inside/SKILL.md");
    assert!(c.blocked(file(&c, "~/repo/tools/skills/other")));
}

#[test]
fn only_a_skill_can_lead_to_a_folder_with_a_private_name() {
    let (f, grant) = repository();
    let entry = "repo/.opencode/skills/sessions/SKILL.md";
    f.link(&skill(&f, "repo/shared/sessions").join("SKILL.md"), entry);
    let c = read(&f, "OpenCode", Some(&grant));
    used(&c, "OpenCode", &format!("~/{entry}"));

    let (f, grant) = repository();
    let text = r#"{"model":"private/model"}"#;
    let settings = f.home("repo/shared/sessions/SKILL.md", text);
    f.link(&settings, "repo/.opencode/opencode.json");
    let c = read(&f, "OpenCode", Some(&grant));
    assert!(c.blocked(file(&c, "~/repo/.opencode/opencode.json")));

    // A command stays closed even if its own file has the name of a skill, and so does a skill
    // without a folder of its own.
    let (f, grant) = repository();
    let roots = [
        ("repo/.opencode", "repo/shared"),
        (".config/opencode", "shared"),
    ];
    let entries = ["commands/SKILL.md", "skills/a.md"];
    for (root, shared) in roots {
        let target = skill(&f, &format!("{shared}/sessions")).join("SKILL.md");
        for entry in entries {
            f.link(&target, &format!("{root}/{entry}"));
        }
    }
    let c = read(&f, "OpenCode", Some(&grant));
    for (root, _) in roots {
        for entry in entries {
            let row = file(&c, &format!("~/{root}/{entry}"));
            assert!(c.blocked(row), "{root}/{entry}");
        }
    }
}

#[test]
fn shared_aliases_do_not_override_the_same_skill() {
    let f = Fixture::new();
    let target = f.home(
        ".agents/skills/demo/SKILL.md",
        "---\nname: demo\ndescription: Brief\n---\nbody",
    );
    for (tool, dir) in [
        ("Kimi Code", ".kimi-code"),
        ("Antigravity CLI", ".gemini/config"),
    ] {
        f.link(target.parent().unwrap(), &format!("{dir}/skills/demo"));
        let c = read(&f, tool, None);
        let row = file(&c, &format!("~/{dir}/skills/demo/SKILL.md"));
        assert_eq!(c.first(row).state, State::Selected);
        assert_eq!(
            c.first(file(&c, "~/.agents/skills/demo/SKILL.md")).state,
            State::Selected
        );
    }
}

#[test]
fn skill_header_survives_all_utf8_splits_at_the_byte_limit() {
    let f = Fixture::new();
    let header = "---\nname: 中文技能\ndescription: 说明\n---\n";
    for character in ['é', '中', '🦀'] {
        for kept in 1..character.len_utf8() {
            let body = format!(
                "{header}{}{character}后续正文",
                "x".repeat(4096 - header.len() - kept)
            );
            f.home(".kimi-code/skills/demo/SKILL.md", &body);
            let c = read(&f, "Kimi Code", None);
            let detail = c
                .entries(file(&c, "~/.kimi-code/skills/demo/SKILL.md"))
                .next()
                .unwrap();
            assert_eq!(detail.name, "中文技能", "{character} kept {kept}");
            assert_eq!(declaration(detail).state, State::Selected);
            assert_eq!(line(detail), Some(2));
        }
    }
}

#[test]
fn skill_header_rejects_invalid_bytes_and_oversized_headers_with_a_readable_label() {
    let f = Fixture::new();
    let header = b"---\nname: wrong\ndescription: demo\n---\n";
    let mut malformed = header.to_vec();
    malformed.push(0xff);
    malformed.resize(4200, b'x');
    f.bytes(".kimi-code/skills/bad/SKILL.md", &malformed);
    f.bytes(
        ".kimi-code/skills/short.md",
        &[header.as_slice(), &[0xe4, 0xb8]].concat(),
    );
    f.home(
        ".kimi-code/skills/big/SKILL.md",
        &format!(
            "---\nname: wrong\ndescription: {}\n---\n",
            "中".repeat(1500)
        ),
    );
    let c = read(&f, "Kimi Code", None);
    for (path, label) in [
        ("bad/SKILL.md", "bad"),
        ("short.md", "short"),
        ("big/SKILL.md", "big"),
    ] {
        let d = c
            .entries(file(&c, &format!("~/.kimi-code/skills/{path}")))
            .next()
            .unwrap();
        assert_eq!(d.name, label);
        assert_eq!(declaration(d).state, State::Unconfirmed);
        assert_eq!(declaration(d).reason, Reason::IncompleteSource);
    }
}

#[test]
fn personal_agents_files_are_selected_by_instruction_rules() {
    let f = Fixture::new();
    for (tool, path) in [
        ("Kimi Code", ".kimi-code/AGENTS.md"),
        ("ZCode", ".zcode/AGENTS.md"),
    ] {
        f.home(path, "Global guidance");
        let c = read(&f, tool, None);
        assert_eq!(
            fact(&c, &format!("~/{path}"), "AGENTS.md").state,
            State::Selected
        );
    }
}
