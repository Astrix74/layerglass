//! Tests installation detection, configuration boundaries, and read-only access by ID for known
//! tools in a temporary home folder and system root.
use crate::reported::{declaration, read, related};

use crate::fixtures::Fixture;
use layerglass_core::model::declaration::{Category, Scope, State};
use layerglass_core::{
    PreviewDirectory, installations,
    model::{FileState, ToolId},
};

#[test]
fn configuration_alone_does_not_prove_installation_and_shared_agents_do_not_identify_a_tool() {
    let f = Fixture::new();
    f.home(".agents/skills/example/SKILL.md", "shared");
    f.home(".local/bin/kimi", "not executable");
    f.home(".codex/archived_sessions/session.json", "{}");
    let all = installations(&f.roots);
    assert_eq!(all.len(), 7);
    assert_eq!(all.iter().filter(|t| t.has_configuration).count(), 1);
    assert!(all.iter().all(|t| !t.installed && t.version.is_none()));
    assert!(all.iter().all(|t| !t.restricted));
}

#[test]
fn version_evidence_distinguishes_applications_npm_and_installer_links() {
    let f = Fixture::new();
    f.home(
        ".npm-global/lib/node_modules/opencode-ai/package.json",
        r#"{"name":"opencode-ai","version":"1.2.3"}"#,
    );
    let native = f.home(".local/share/claude/versions/2.1.3", "not a command");
    f.link(&native, ".local/bin/claude");
    f.system(
        "Applications/ZCode.app/Contents/Info.plist",
        r#"<?xml version="1.0" encoding="UTF-8"?>
           <plist version="1.0"><dict>
             <key>CFBundleExecutable</key><string>ZCode</string>
             <key>CFBundleShortVersionString</key><string>1.5.6</string>
           </dict></plist>"#,
    );
    f.system(
        "Applications/ZCode.app/Contents/MacOS/ZCode",
        "not a command",
    );
    f.home(
        ".npm-global/lib/node_modules/openclaw/package.json",
        r#"{"version":"1.2.3\ncorrupt"}"#,
    );
    let all = installations(&f.roots);
    for (name, channel, version) in [
        ("OpenCode", "npm", "1.2.3"),
        ("Claude Code", "CLI", "2.1.3"),
        ("ZCode", "macOS", "1.5.6"),
    ] {
        let found = all.iter().find(|i| i.name == name).unwrap();
        assert!(found.installed);
        assert_eq!(found.channel.as_deref(), Some(channel));
        assert_eq!(found.version.as_deref(), Some(version));
    }
    assert_eq!(all.iter().filter(|t| t.installed).count(), 3);
}

#[test]
fn the_installer_version_is_the_entry_the_launcher_points_to() {
    let f = Fixture::new();
    let program = f.home(
        ".local/share/claude/versions/bundles/2.1.358@2e91.ab78/claude.app/Contents/MacOS/claude",
        "not a command",
    );
    f.link(&program, ".local/share/claude/versions/2.1.358");
    let entry = f.path(".local/share/claude/versions/2.1.358");
    f.link(&entry, ".local/bin/claude");

    let all = installations(&f.roots);
    let claude = all.iter().find(|i| i.name == "Claude Code").unwrap();
    assert_eq!(claude.version.as_deref(), Some("2.1.358"));
    assert_eq!(claude.clients.len(), 1);
    assert_eq!(
        claude.clients[0].location,
        "~/.local/share/claude/versions/2.1.358"
    );
    let report = layerglass_core::scan(&f.roots);
    let tool = &report.report().tools[0];
    assert_eq!(tool.version.as_deref(), Some("2.1.358"));
}

#[test]
fn opencode_shows_fallbacks_project_skills_and_masked_jsonc() {
    let f = Fixture::new();
    f.home(
        ".config/opencode/opencode.jsonc",
        r#"{
        // Note
        "model": "openai/example", "endpoint":"https://example.org/",
        "apiKey": /* comment */ "secret-value",
    }"#,
    );
    f.home(".config/opencode/AGENTS.md", "personal");
    f.home(".claude/CLAUDE.md", "fallback");
    f.home("project/CLAUDE.md", "project fallback");
    f.home("project/AGENTS.md", "project");
    f.home("project/.opencode/skills/prepare/SKILL.md", "skill");
    f.home("project/.opencode/skills/prepare/other.sh", "other");
    let p = PreviewDirectory::open(&f.path("project"), &f.roots).unwrap();
    let c = read(&f, "OpenCode", Some(&p));
    assert!(!c.incomplete);
    assert_eq!(c.files.len(), 6);
    assert_eq!(
        c.files
            .iter()
            .filter(|r| c.first(r).state == State::Overridden)
            .count(),
        2
    );
    assert_eq!(
        c.files
            .iter()
            .filter(|r| c.first(r).category == Category::Skills)
            .count(),
        1
    );
    let json = c.scan.read_file(&c.files[0].id).unwrap();
    assert!(json.state == FileState::Text);
    assert!(json.text.contains("••••••••"));
    assert!(json.text.contains("https://example.org/"));
    assert!(!json.text.contains("secret-value"));
}

#[test]
fn zcode_only_registers_known_instructions_and_revocation_ends_access() {
    let f = Fixture::new();
    f.home(".zcode/AGENTS.md", "personal");
    f.home("project/AGENTS.md", "project");
    f.home("project/CLAUDE.md", "irrelevant");
    f.home("project/subdir/AGENTS.md", "irrelevant");
    let p = PreviewDirectory::open(&f.path("project"), &f.roots).unwrap();
    let c = read(&f, "ZCode", Some(&p));
    assert_eq!(c.files.len(), 2);
    assert_eq!(c.scan.read_file(&c.files[1].id).unwrap().text, "project");
    assert!(
        read(&f, "ZCode", None)
            .scan
            .read_file(&c.files[1].id)
            .is_err()
    );
    p.revoke();
    assert!(c.scan.read_file(&c.files[1].id).is_err());
    let new = PreviewDirectory::open(&f.path("project"), &f.roots).unwrap();
    assert!(
        read(&f, "ZCode", Some(&new))
            .scan
            .read_file(&c.files[1].id)
            .is_err()
    );
}

#[test]
fn kimi_details_require_a_registered_unchanged_source_and_mask_broken_json() {
    let f = Fixture::new();
    f.home(
        ".kimi-code/config.toml",
        "api_key = \"private-value\"\nmodel = \"example\"",
    );
    f.home(
        ".kimi-code/mcp.json",
        r#"{"mcpServers":{"token":"private-value""#,
    );
    f.home(".kimi-code/credentials/auth.json", "{}");
    let c = read(&f, "Kimi Code", None);
    assert_eq!(c.files.len(), 2);
    let t = c.scan.read_file(&c.files[0].id).unwrap();
    assert!(t.text.contains("example"));
    assert!(!t.text.contains("private-value"));
    let bad = c.scan.read_file(&c.files[1].id).unwrap();
    assert_eq!(bad.state, FileState::Text);
    assert!(bad.text.contains("mcpServers") && !bad.text.contains("private-value"));
    assert!(c.files[1].error.is_some());
    assert!(c.scan.read_file("unknown-id").is_err());
    f.home(".kimi-code/config.toml", "other = 1");
    assert!(c.scan.read_file(&c.files[0].id).is_err());
    assert!(ToolId::try_from("../.kimi-code/config.toml".to_string()).is_err());
}

#[test]
fn openclaw_excludes_session_and_memory_data() {
    let f = Fixture::new();
    f.home(".openclaw/openclaw.json", "{}");
    f.home(".openclaw/workspace/SOUL.md", "soul");
    f.home(".openclaw/workspace/memory/AGENTS.md", "private");
    f.home(".openclaw/agents/main/sessions/run.jsonl", "private");
    let c = read(&f, "OpenClaw", None);
    assert_eq!(c.files.len(), 2);
    assert_eq!(c.first(&c.files[1]).scope, Scope::DefaultWorkspace);
    assert_eq!(c.scan.read_file(&c.files[1].id).unwrap().text, "soul");
}

#[test]
fn redirected_project_configuration_root_cannot_grant_another_directory() {
    let f = Fixture::new();
    f.home("elsewhere/skills/name/SKILL.md", "outside");
    f.home("elsewhere/opencode.json", "{}");
    f.link(&f.path("elsewhere"), "project/.opencode");
    let p = PreviewDirectory::open(&f.path("project"), &f.roots).unwrap();
    let c = read(&f, "OpenCode", Some(&p));
    assert!(c.incomplete);
    assert_eq!(c.files.len(), 2);
    for entry in &c.files {
        assert!(entry.path.ends_with("opencode.json") || entry.path.ends_with("/skills"));
        assert_eq!(
            c.first(entry).problem,
            Some(layerglass_core::model::ReferenceProblem::OutsideScope)
        );
        assert!(c.blocked(entry));
    }
}

#[test]
fn opencode_orders_ancestor_project_hidden_and_system_settings_without_whole_file_shadowing() {
    let f = Fixture::new();
    f.home(
        ".config/opencode/opencode.json",
        r#"{"model":"p/personal","provider":{"example":{"apiKey":"hidden-field"}}}"#,
    );
    f.home("repo/opencode.json", r#"{"model":"p/parent"}"#);
    f.home(
        "repo/app/opencode.json",
        r#"{"model":"p/child","instructions":["docs/style.md"]}"#,
    );
    f.home("repo/app/docs/style.md", "style");
    f.home(
        "repo/app/.opencode/opencode.json",
        r#"{"model":"p/hidden"}"#,
    );
    f.system(
        "Library/Application Support/opencode/opencode.json",
        r#"{"model":"p/managed"}"#,
    );
    let p = PreviewDirectory::open(&f.path("repo/app"), &f.roots).unwrap();
    let c = read(&f, "OpenCode", Some(&p));
    // The report groups entries by personal and project scope. Follow the linked IDs of the `model`
    // declarations to check the actual override order.
    assert_eq!(
        c.files
            .iter()
            .filter(|r| c.first(r).category == Category::Settings)
            .count(),
        5
    );
    let mut files = vec![&c.files[0]];
    while files.len() < 5 {
        let path = c.related_path(c.first(files.last().unwrap())).unwrap();
        files.push(c.files.iter().find(|f| f.path == path).unwrap());
    }
    assert_eq!(
        files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
        [
            "~/.config/opencode/opencode.json",
            "~/repo/opencode.json",
            "~/repo/app/opencode.json",
            "~/repo/app/.opencode/opencode.json",
            "/Library/Application Support/opencode/opencode.json"
        ]
    );
    for (i, r) in files.iter().enumerate() {
        let model = declaration(c.entries(r).find(|item| item.name == "model").unwrap());
        if let Some(next) = files.get(i + 1) {
            assert_eq!(model.state, State::Overridden);
            assert_eq!(related(model), Some(next.id.as_str()));
        } else {
            assert_eq!(model.state, State::Selected);
        }
    }
    assert!(
        c.entries(files[0])
            .any(|i| declaration(i).category == Category::Providers)
    );
    assert_eq!(
        c.related_path(c.first(c.files.last().unwrap())),
        Some(files[2].path.as_str())
    );
    assert!(
        !c.scan
            .read_file(&c.files[0].id)
            .unwrap()
            .text
            .contains("hidden-field")
    );
}

#[test]
fn zcode_only_nonempty_native_mcp_hides_the_compatible_file_in_the_same_scope() {
    let f = Fixture::new();
    f.home(
        ".zcode/cli/config.json",
        r#"{"mcp":{"servers":{"local":{"command":"a"},"broken":{}}}}"#,
    );
    f.home(".agents/mcp.json", r#"{"mcpServers":{"other":{}}}"#);
    f.home("project/.zcode/config.json", r#"{"mcp":{"servers":{}}}"#);
    f.home(
        "project/.agents/mcp.json",
        r#"{"mcpServers":{"broken":{}}}"#,
    );
    let p = PreviewDirectory::open(&f.path("project"), &f.roots).unwrap();
    let c = read(&f, "ZCode", Some(&p));
    assert_eq!(
        c.related_path(c.first(&c.files[1])),
        Some("~/.zcode/cli/config.json")
    );
    // The native project manifest is empty, but the compatibility manifest still parses. Both empty
    // connections retain their original errors.
    for n in [0, 3] {
        let broken = c.entries(&c.files[n]).find(|i| i.name == "broken");
        let broken = declaration(broken.unwrap());
        assert_eq!(broken.category, Category::Mcp);
        assert_eq!(broken.state, State::Invalid);
    }
    // Use valid connections to check which relationships between matching names across scopes
    // appear in the report.
    f.home(
        ".zcode/cli/config.json",
        r#"{"mcp":{"servers":{"local":{"command":"a"}}}}"#,
    );
    f.home(
        "project/.agents/mcp.json",
        r#"{"mcpServers":{"local":{"command":"b"}}}"#,
    );
    let valid = read(&f, "ZCode", Some(&p));
    assert_eq!(valid.first(&valid.files[3]).state, State::Overridden);
    assert_eq!(
        related(valid.first(&valid.files[3])),
        Some(valid.files[0].id.as_str())
    );
}

#[test]
fn openclaw_nested_json5_includes_keep_the_workspace_and_secrets_in_scope() {
    let f = Fixture::new();
    f.home(
        ".openclaw/openclaw.json",
        r#"{ agents: { $include: './agents.json5' }, gateway: { token: 'private-token' }, }"#,
    );
    f.home(
        ".openclaw/agents.json5",
        r#"{ defaults: { workspace: '~/.openclaw/custom', }, token:'private-token', }"#,
    );
    f.home(".openclaw/custom/SOUL.md", "selected");
    f.home(".openclaw/workspace/SOUL.md", "other");
    let c = read(&f, "OpenClaw", None);
    assert_eq!(c.files.len(), 3);
    assert!(!c.incomplete);
    assert_eq!(
        c.related_path(c.first(&c.files[1])),
        Some("~/.openclaw/openclaw.json")
    );
    assert_eq!(c.first(&c.files[2]).scope, Scope::ConfiguredWorkspace);
    assert_eq!(c.scan.read_file(&c.files[2].id).unwrap().text, "selected");
    for i in 0..2 {
        let text = c.scan.read_file(&c.files[i].id).unwrap();
        assert_eq!(text.state, FileState::Text);
        assert!(text.text.contains(
            [
                "$include: './agents.json5'",
                "workspace: '~/.openclaw/custom'"
            ][i]
        ));
        assert!(text.text.contains("••••••••") && !text.text.contains("private-token"));
    }
}

#[test]
fn openclaw_cycles_parent_paths_and_auth_are_unavailable() {
    let f = Fixture::new();
    f.home(
        ".openclaw/openclaw.json",
        r#"{ $include: ["./a.json5","../secret.json","credentials/passwords.json"] }"#,
    );
    f.home(".openclaw/a.json5", r#"{ $include: "./openclaw.json" }"#);
    f.home(".openclaw/credentials/passwords.json", "{}");
    f.home("secret.json", "{}");
    let c = read(&f, "OpenClaw", None);
    assert_eq!(c.files.len(), 2);
    assert!(c.incomplete);
}

#[test]
fn workspace_rules_stop_at_repository_boundary_and_ignore_nested_skill_documents() {
    let f = Fixture::new();
    f.home("GEMINI.md", "outside");
    f.home("repo/.git/HEAD", "ref: refs/heads/main");
    f.home("repo/GEMINI.md", "inherited");
    f.home(
        "repo/app/.agents/skills/a/examples/SKILL.md",
        "unregistered",
    );
    f.home("repo/app/.kimi-code/mcp.json", "{}");
    f.home("repo/.kimi-code/mcp.json", "{}");
    f.home("repo/.kimi-code/skills/a/README.md", "documentation only");
    let p = PreviewDirectory::open(&f.path("repo/app"), &f.roots).unwrap();
    let a = read(&f, "Antigravity CLI", Some(&p));
    assert_eq!(a.files.len(), 1);
    assert_eq!(a.files[0].path, "~/repo/GEMINI.md");
    let k = read(&f, "Kimi Code", Some(&p));
    assert_eq!(k.files.len(), 1);
    assert_eq!(k.files[0].path, "~/repo/app/.kimi-code/mcp.json");
}

#[test]
fn redirected_include_never_grants_access_to_auth_documents() {
    let f = Fixture::new();
    f.home(".openclaw/openclaw.json", r#"{ $include: "extra.json5" }"#);
    let auth = f.home(".openclaw/agents/main/auth-profiles.json", "{}");
    f.link(&auth, ".openclaw/extra.json5");
    let c = read(&f, "OpenClaw", None);
    assert!(c.incomplete && c.blocked(&c.files[1]));
}

#[test]
fn depth_and_text_size_limits_are_visible_and_never_return_partial_secrets() {
    let f = Fixture::new();
    let deep = format!(".config/opencode/skills/{}SKILL.md", "nested/".repeat(16));
    f.home(&deep, "beyond limit");
    f.home(
        ".config/opencode/opencode.json",
        &"x".repeat(4 * 1024 * 1024 + 1),
    );
    let c = read(&f, "OpenCode", None);
    assert!(c.incomplete);
    assert_eq!(c.files.len(), 1);
    assert_eq!(c.files[0].state, FileState::TooLarge);
    let view = c.scan.read_file(&c.files[0].id).unwrap();
    assert_eq!(view.state, FileState::TooLarge);
    assert!(view.text.is_empty());
}

#[test]
fn opencode_plural_components_are_visible_and_unique() {
    let f = Fixture::new();
    f.home(
        ".config/opencode/opencode.json",
        r#"{"providers":{"layerglass":{}},"commands":{"run":{"template":"test"}},"permissions":[],"command":{"legacy":{"template":"test"}}}"#,
    );
    let c = read(&f, "OpenCode", None);
    assert_eq!(
        c.entries(&c.files[0])
            .map(|i| declaration(i).category.key())
            .filter(|k| *k != "Settings")
            .collect::<Vec<_>>(),
        ["Commands", "Commands", "Providers"]
    );
}

#[test]
fn inherited_opencode_settings_cannot_expand_project_or_follow_redirects() {
    let f = Fixture::new();
    f.home(
        "outer/opencode.json",
        r#"{"instructions":["outside.md","inner/allowed.md","inner/link.md"]}"#,
    );
    let outside = f.home("outer/outside.md", "private");
    f.home("outer/inner/allowed.md", "visible");
    f.link(&outside, "outer/inner/link.md");
    let p = PreviewDirectory::open(&f.path("outer/inner"), &f.roots).unwrap();
    let c = read(&f, "OpenCode", Some(&p));
    assert!(c.incomplete);
    assert!(c.files.iter().all(|v| !v.path.ends_with("outside.md")));
    let bodies = c
        .files
        .iter()
        .filter(|v| c.first(v).category == Category::Instructions && v.path.ends_with(".md"))
        .filter_map(|r| c.scan.read_file(&r.id).ok())
        .map(|t| t.text)
        .collect::<Vec<_>>();
    assert_eq!(bodies, ["visible"]);
}

#[test]
fn managed_opencode_plist_never_reveals_secret_values() {
    let f = Fixture::new();
    f.system("Library/Managed Preferences/ai.opencode.managed.plist",r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>apiKey</key><string>hidden-value</string><key>model</key><string>known</string></dict></plist>"#);
    let c = read(&f, "OpenCode", None);
    let t = c.scan.read_file(&c.files[0].id).unwrap();
    assert!(
        serde_json::from_str::<serde_json::Value>(&t.text).is_ok()
            && t.text.contains("••••••••")
            && t.text.contains("known")
    );
    assert!(!t.text.contains("hidden-value"));
}

#[test]
#[allow(clippy::disallowed_methods)]
fn multiply_linked_files_are_unavailable_even_if_added_after_discovery() {
    let f = Fixture::new();
    let source = f.home("project/AGENTS.md", "private");
    let p = PreviewDirectory::open(&f.path("project"), &f.roots).unwrap();
    let first = read(&f, "ZCode", Some(&p));
    assert!(first.scan.read_file(&first.files[0].id).is_ok());
    std::fs::hard_link(source, f.path("private.md")).unwrap();
    assert!(first.scan.read_file(&first.files[0].id).is_err());
    let c = read(&f, "ZCode", Some(&p));
    assert!(c.incomplete && c.blocked(&c.files[0]));
}

#[test]
fn a_skill_may_share_its_name_with_a_private_folder() {
    let skill = |name: &str| format!("---\nname: {name}\ndescription: sample\n---\nbody");
    for (tool, dir) in [
        ("Antigravity CLI", ".gemini/config/skills"),
        ("Kimi Code", ".kimi-code/skills"),
        ("OpenClaw", ".openclaw/skills"),
        ("OpenCode", ".config/opencode/skills"),
        ("ZCode", ".zcode/skills"),
    ] {
        let f = Fixture::new();
        for name in ["memory", "credentials", "sessions"] {
            f.home(&format!("{dir}/{name}/SKILL.md"), &skill(name));
            // Other content in the directory still goes unread.
            f.home(&format!("{dir}/{name}/inner/SKILL.md"), &skill("inner"));
            f.home(&format!("{dir}/{name}/token.md"), "private-token");
        }
        let c = read(&f, tool, None);
        assert!(!c.incomplete, "{tool}");
        let mut paths: Vec<_> = c.files.iter().map(|file| file.path.clone()).collect();
        paths.sort();
        let expected: Vec<_> = ["credentials", "memory", "sessions"]
            .iter()
            .map(|name| format!("~/{dir}/{name}/SKILL.md"))
            .collect();
        assert_eq!(paths, expected, "{tool}");
        for file in &c.files {
            assert_eq!(
                c.first(file).state,
                State::Selected,
                "{tool}: {}",
                file.path
            );
            assert!(
                c.scan.read_file(&file.id).unwrap().text.contains("body"),
                "{tool}"
            );
        }
    }
}

#[cfg(unix)]
#[test]
#[allow(clippy::disallowed_methods)]
fn installer_skips_nonversions_but_keeps_the_first_version_entry() {
    use std::os::unix::fs::PermissionsExt;
    for (name, expected) in [
        ("current", Some("2.1.358")),
        ("stable.sh", Some("2.1.358")),
        ("2.sh", Some("2.1.358")),
        ("2.1.sh", Some("2.1.358")),
        ("v2.1.345-beta.1", Some("2.1.345-beta.1")),
        ("2.1.333", Some("2.1.333")),
        ("custom", None),
    ] {
        let f = Fixture::new();
        let target = if expected.is_some() {
            ".local/share/claude/versions/2.1.358"
        } else {
            "elsewhere/wrapper.sh"
        };
        let p = f.home(target, "fixture");
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        let entry = f.link(&p, &format!(".local/share/claude/versions/{name}"));
        f.link(&entry, ".local/bin/claude");
        let all = installations(&f.roots);
        let i = all.iter().find(|i| i.name == "Claude Code").unwrap();
        assert!(i.installed);
        assert_eq!(i.version.as_deref(), expected);
        assert_eq!(
            layerglass_core::scan(&f.roots).report().tools[0]
                .version
                .as_deref(),
            expected
        );
    }
}
