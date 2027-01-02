//! Checks shared sources and installation evidence for each tool when several tools coexist. A
//! problem with one tool mustn't affect another.
use crate::fixtures::Fixture;
use layerglass_core::model::declaration::{Reason, State};
use layerglass_core::{
    NoPreferences, PreviewDirectory, Scan, change_matters,
    model::{Detail, KindId, ToolId},
    rules, scan, scan_with_preview, search,
};
use std::sync::Arc;

#[test]
fn common_skill_tracks_three_readers_and_separates_a_copy() {
    let f = Fixture::new();
    let body = "---\nname: shared\ndescription: Brief\n---\ncontent\n";
    let shared = f.home(".agents/skills/shared/SKILL.md", body);
    f.home(".config/opencode/opencode.json", "{}");
    f.home(".kimi-code/config.toml", "");
    f.home(".zcode/cli/config.json", "{}");
    f.home(".codex/config.toml", "");
    f.home(".claude/skills/shared/SKILL.md", body);
    let before = scan(&f.roots);
    assert!(change_matters(&before.watch_paths(), &shared));
    let report = before.report();
    let original = report
        .files
        .iter()
        .find(|file| file.path == "~/.agents/skills/shared/SKILL.md")
        .unwrap();
    let copy = report
        .files
        .iter()
        .find(|file| file.path == "~/.claude/skills/shared/SKILL.md")
        .unwrap();
    assert_ne!(original.real, copy.real);
    let groups = rules::setup_relations(report, &[]);
    let group = groups
        .sources
        .iter()
        .find(|g| g.real == original.real)
        .unwrap();
    assert!(
        group
            .entries
            .iter()
            .map(|e| e.tool)
            .collect::<std::collections::HashSet<_>>()
            .len()
            >= 3
    );
    assert!(group.applicable);
    assert!(!group.entries.iter().any(|entry| entry.file == copy.id));
    f.home(
        ".agents/skills/shared/SKILL.md",
        "---\nname: shared\n---\nchanged body",
    );
    assert!(before.read_file(&original.id).is_err());
    let updated = scan(&f.roots);
    assert!(
        updated
            .read_file(&original.id)
            .unwrap()
            .text
            .contains("changed body")
    );
}

/// Uses the same authorization and full report as the native window. Derives no conclusions
/// directly from the separate file catalog.
fn preview(f: &Fixture, directory: &str) -> (Scan, PreviewDirectory) {
    let preview = PreviewDirectory::open(&f.path(directory), &f.roots).unwrap();
    let snapshot = scan_with_preview(&f.roots, Arc::new(NoPreferences), Some(&preview), |_| {});
    (snapshot, preview)
}

#[test]
fn native_instruction_order_survives_project_merge_and_replaces_obsolete_personal_references() {
    let f = Fixture::new();
    f.home(".zcode/AGENTS.md", "ZCode");
    f.home(".config/opencode/AGENTS.md", "OpenCode");
    f.home(
        ".config/opencode/opencode.json",
        r#"{"instructions":["docs/style.md","docs/work.md"]}"#,
    );
    f.home(".config/opencode/docs/style.md", "onlypersonalword");
    f.home("repo/AGENTS.md", "ancestor");
    f.home("repo/app/AGENTS.md", "project");
    f.home("repo/app/.zcode/config.json", "{}");
    f.home("repo/app/opencode.json", "{}");
    f.home("repo/app/docs/style.md", "project file");
    f.home("repo/app/docs/work.md", "another project file");
    let (snapshot, project) = preview(&f, "repo/app");
    let report = snapshot.report();
    let path = |id: &str| {
        report
            .files
            .iter()
            .find(|f| f.id == id)
            .unwrap()
            .path
            .as_str()
    };
    for (name, expected) in [
        ("zCode", vec!["~/.zcode/AGENTS.md", "~/repo/app/AGENTS.md"]),
        (
            "openCode",
            vec![
                "~/.config/opencode/AGENTS.md",
                "~/repo/app/AGENTS.md",
                "~/repo/AGENTS.md",
                "~/repo/app/docs/style.md",
                "~/repo/app/docs/work.md",
            ],
        ),
    ] {
        let tool = ToolId::try_from(name.to_owned()).unwrap();
        let page = rules::project_view(report, &[], tool, &project.id())
            .unwrap()
            .0;
        let instructions = page
            .kinds
            .iter()
            .find(|k| k.id == KindId::CodexInstructions)
            .unwrap();
        assert_eq!(
            instructions
                .items
                .iter()
                .map(|item| path(&item.file))
                .collect::<Vec<_>>(),
            expected
        );
        assert!(instructions.items.iter().all(
            |item| matches!(&item.detail, Detail::Declaration(fact) if fact.state==State::Selected)
        ));
        assert!(
            page.files
                .iter()
                .all(|f| path(&f.file) != "~/.config/opencode/docs/style.md")
        );
        if name == "openCode" {
            let setup = &report.tools.iter().find(|t| t.id == tool).unwrap().setups[0];
            let project_id = project.id();
            let scope = search::SearchSelection {
                shown: &[],
                range: search::SearchRange::Project(&project_id),
            };
            let query = search::read_query("onlypersonalword");
            let ids = std::slice::from_ref(&setup.id);
            let outside = snapshot
                .search_text_until(ids, &query.file_words, None, || false)
                .hits;
            assert!(!outside.is_empty());
            assert!(
                snapshot
                    .search_text_until(ids, &query.file_words, Some(scope), || false)
                    .hits
                    .is_empty()
            );
            let language = layerglass_core::model::Language::En;
            assert!(
                scope
                    .rank(report, &query, &outside, None, language, &|| false)
                    .is_empty()
            );
            let files = scope.rank(
                report,
                &search::read_query("style.md"),
                &[],
                None,
                language,
                &|| false,
            );
            assert!(files.iter().flat_map(|group| &group.results).all(|row| {
                row.file
                    .as_deref()
                    .is_none_or(|file| path(file) != "~/.config/opencode/docs/style.md")
            }));
            assert!(
                setup
                    .files
                    .iter()
                    .any(|f| path(&f.file) == "~/.config/opencode/docs/style.md")
            );
            assert!(setup.kinds.iter().flat_map(|k| &k.items).any(
                |i| matches!(&i.detail,Detail::Declaration(fact) if fact.state==State::Unconfirmed)
            ));
        }
    }
}

#[test]
fn opencode_entries_appear_once_in_their_own_categories() {
    let f = Fixture::new();
    f.home(
        ".config/opencode/opencode.json",
        r#"{
       "providers":{"demo":{"apiKey":"synthetic-private-key"}},
       "commands":{"run":{"template":"demo"}},"permissions":[],
       "mcp":{"servers":{"docs":{"type":"local","command":["test"]}}}
    }"#,
    );
    f.home("repo/opencode.json", "{}");
    let (snapshot, project) = preview(&f, "repo");
    let report = snapshot.report();
    let tool = ToolId::try_from("openCode".to_owned()).unwrap();
    let setup = &report.tools.iter().find(|t| t.id == tool).unwrap().setups[0];
    let page = rules::project_view(report, &[], tool, &project.id())
        .unwrap()
        .0;
    for kinds in [&setup.kinds, &page.kinds] {
        let list = kinds
            .iter()
            .flat_map(|kind| &kind.items)
            .collect::<Vec<_>>();
        for category in ["Providers", "Commands", "Settings", "MCP"] {
            let matching = list
                .iter()
                .filter(
                    |item| matches!(&item.detail,Detail::Declaration(f) if f.category.key()==category && (category!="Settings" || item.name=="permissions")),
                )
                .collect::<Vec<_>>();
            assert_eq!(matching.len(), 1, "{category}");
            let Detail::Declaration(fact) = &matching[0].detail else {
                panic!()
            };
            assert_eq!(fact.state, State::Selected);
            if category == "Providers" {
                assert_eq!(matching[0].lines.unwrap().from, 2);
            }
        }
    }
    assert!(!format!("{report:?}").contains("synthetic-private-key"));
}

#[test]
fn project_file_states_follow_local_disabling_without_changing_the_personal_view() {
    let f = Fixture::new();
    f.home(
        ".kimi-code/mcp.json",
        r#"{"mcpServers":{"docs":{"command":"reader"}}}"#,
    );
    f.home(
        "repo/.kimi-code/mcp.json",
        r#"{"mcpServers":{"docs":{"enabled":false}}}"#,
    );
    // Kimi reads project servers only after the project is trusted. Disable that check here.
    f.home(
        ".kimi-code/config.toml",
        "[workspace]\nrequire_trust = false\n",
    );
    let (snapshot, project) = preview(&f, "repo");
    let report = snapshot.report();
    let tool = ToolId::try_from("kimiCode".to_owned()).unwrap();
    let setup = &report.tools.iter().find(|t| t.id == tool).unwrap().setups[0];
    let page = rules::project_view(report, &[], tool, &project.id())
        .unwrap()
        .0;
    let idle = |files: &[layerglass_core::model::SetupFile]| {
        let servers = files.iter().filter(|file| {
            let meta = report.files.iter().find(|meta| meta.id == file.file);
            meta.unwrap().path.ends_with("mcp.json")
        });
        servers.map(|file| file.idle).collect::<Vec<_>>()
    };
    assert_eq!(idle(&setup.files), [false]);
    assert_eq!(idle(&page.files), [true, true]);
    let items = &page
        .kinds
        .iter()
        .find(|k| k.id == KindId::Mcp)
        .unwrap()
        .items;
    assert_eq!(items.len(), 2);
    assert!(
        matches!(&items[0].detail, Detail::Declaration(fact) if fact.state==State::Overridden && fact.relations.first().map(|r|r.file.as_str())==Some(items[1].file.as_str()))
    );
    assert!(
        matches!(&items[1].detail, Detail::Declaration(fact) if fact.state==State::Disabled && fact.relations.first().map(|r|r.file.as_str())==Some(items[0].file.as_str()))
    );
}

#[test]
#[allow(clippy::disallowed_methods)] // Replaces discovered directories only inside the fixture.
fn dynamic_directories_notice_new_files_but_do_not_subscribe_to_unauthorized_targets() {
    let f = Fixture::new();
    f.home(
        ".kimi-code/config.toml",
        "extra_skill_dirs = [\"custom\", \"../../other\", \"linked\"]\n",
    );
    f.home("repo/.kimi-code/mcp.json", "{}");
    f.home(
        "repo/.agents/skills.json",
        r#"{"entries":[{"path":"team"}]}"#,
    );
    f.home(
        "repo/opencode.json",
        r#"{"instructions":["docs/**/*.md","one/*.md","future/readme.md"]}"#,
    );
    for dir in ["custom", "team", "docs", "one"] {
        f.home(&format!("repo/{dir}/.keep"), "");
    }
    // Exclude directories outside the home folder and links from the project to external
    // directories from the watch list.
    f.home("other/.keep", "");
    f.link(&f.path("other"), "repo/linked");
    let (snapshot, grant) = preview(&f, "repo");
    let watched = snapshot.watch_paths();
    for path in [
        "repo/custom/new.md",
        "repo/team/new/SKILL.md",
        "repo/docs/nested/new.md",
        "repo/one/new.md",
    ] {
        let added = f.home(path, "---\nname: new\ndescription: test\n---\nbody");
        assert!(change_matters(&watched, &added), "{path}");
    }
    assert!(change_matters(&watched, &f.path("repo/future")));
    assert!(!change_matters(&watched, &f.path("other/unrelated.md")));
    assert!(!change_matters(&watched, &f.path("repo/one/unrelated.txt")));
    assert!(!change_matters(
        &watched,
        &f.path("repo/one/nested/ignored.md")
    ));
    // Access granted through the picker remains valid. Redirect a discovered subdirectory outside
    // the allowed scope before the watch starts.
    std::fs::rename(f.path("repo/custom"), f.path("repo/old")).unwrap();
    f.link(&f.path("other"), "repo/custom");
    let changed = snapshot.watch_paths();
    assert!(!change_matters(&changed, &f.path("other/unrelated.md")));
    assert!(change_matters(&changed, &f.path("repo/custom")));
    grant.revoke();
    assert!(snapshot.watch_paths().is_empty());
}

#[test]
fn desktop_cask_omits_terminal_settings_and_parent_manifest_identifies_project_only_client() {
    let f = Fixture::new();
    f.system("opt/homebrew/Caskroom/opencode-desktop/1.2.3/entry", "");
    f.home(".config/opencode/tui.json", "{}");
    f.home("repo/.git/HEAD", "ref: refs/heads/main");
    f.home("repo/.agents/mcp_config.json", "{}");
    f.home("repo/app/.keep", "");
    let (snapshot, grant) = preview(&f, "repo/app");
    let client = &snapshot
        .installations()
        .iter()
        .find(|h| h.name == "OpenCode")
        .unwrap()
        .clients[0];
    assert!(client.desktop);
    assert_eq!(client.channel, "Homebrew");
    assert!(
        snapshot
            .report()
            .files
            .iter()
            .all(|f| !f.path.ends_with("/tui.json"))
    );
    let id = ToolId::try_from("antigravityCli".to_owned()).unwrap();
    let tool = snapshot
        .report()
        .tools
        .iter()
        .find(|tool| tool.id == id)
        .unwrap();
    assert_eq!(tool.status, layerglass_core::model::ToolStatus::ProjectOnly);
    assert!(tool.setups[0].files.is_empty());
    let page = rules::project_view(snapshot.report(), &[], id, &grant.id())
        .unwrap()
        .0;
    assert!(!page.files.is_empty());
}

/// Simulates a desktop entry point with an app bundle under the system root without running the
/// bundled executable.
fn desktop(f: &Fixture, name: &str, id: &str, version: &str) {
    f.system(
        &format!("Applications/{name}.app/Contents/Info.plist"),
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
    <plist version="1.0"><dict>
    <key>CFBundleIdentifier</key><string>{id}</string>
    <key>CFBundleExecutable</key><string>client</string>
    <key>CFBundleShortVersionString</key><string>{version}</string>
    </dict></plist>"#
        ),
    );
    f.system(
        &format!("Applications/{name}.app/Contents/MacOS/client"),
        "fixture",
    );
}

#[test]
fn zcode_desktop_reads_user_mcp_and_ignores_compatibility_file() {
    let f = Fixture::new();
    desktop(&f, "ZCode", "example.zcode", "4.2.1");
    f.home(
        ".zcode/cli/config.json",
        r#"{"mcp":{"servers":{"docs":{"command":"fixture"}}}}"#,
    );
    f.home(
        ".agents/mcp.json",
        r#"{"mcpServers":{"other":{"command":"fixture"}}}"#,
    );
    let snapshot = scan(&f.roots);
    assert!(
        snapshot
            .installations()
            .iter()
            .find(|h| h.name == "ZCode")
            .unwrap()
            .clients[0]
            .desktop
    );
    let tool = snapshot
        .report()
        .tools
        .iter()
        .find(|t| t.id == ToolId::try_from("zCode".to_owned()).unwrap())
        .unwrap();
    let items = &tool.setups[0]
        .kinds
        .iter()
        .find(|k| k.id == KindId::Mcp)
        .unwrap()
        .items;
    assert!(items.iter().any(|i| i.name == "docs"
        && matches!(&i.detail, Detail::Declaration(d) if d.state == State::Selected)));
    assert!(items.iter().any(
        |i| matches!(&i.detail, Detail::Declaration(d) if d.reason == Reason::IgnoredCompatibilityFile)
    ));
}

#[test]
fn unrelated_gaps_preserve_independent_loading_conclusions() {
    let f = Fixture::new();
    for (file, broken) in [
        (".kimi-code/AGENTS.md", ".kimi-code/mcp.json"),
        (
            ".config/opencode/tui.json",
            ".config/opencode/opencode.json",
        ),
        (
            ".gemini/config/hooks.json",
            ".gemini/config/mcp_config.json",
        ),
    ] {
        f.home(file, "{}");
        f.home(broken, "{");
    }
    f.home(".gemini/antigravity-cli/settings.json", "{}");
    let snapshot = scan(&f.roots);
    let report = snapshot.report();
    for (path, state) in [
        ("~/.kimi-code/AGENTS.md", "Selected"),
        ("~/.config/opencode/tui.json", "Declared"),
        ("~/.gemini/config/hooks.json", "Declared"),
    ] {
        let file = report.files.iter().find(|f| f.path == path).unwrap();
        let item = report
            .tools
            .iter()
            .flat_map(|t| &t.setups)
            .flat_map(|s| &s.kinds)
            .flat_map(|k| &k.items)
            .find(|i| i.file == file.id)
            .unwrap();
        assert!(
            matches!(&item.detail, Detail::Declaration(d) if d.state.key() == state),
            "{path}: {:?}",
            item.detail
        );
    }
}

#[test]
fn runtime_choices_and_missing_overrides_are_not_unreadable_references() {
    let f = Fixture::new();
    f.home(
        ".zcode/cli/config.json",
        r#"{"model":{"main":"team/m"},"mcp":{"servers":{"docs":{"command":"personal"}}}}"#,
    );
    f.home(
        "repo/.zcode/config.json",
        r#"{"mcp":{"servers":{"docs":{"command":"project"}}}}"#,
    );
    f.home(
        ".kimi-code/mcp.json",
        r#"{"mcpServers":{"docs":{"command":"fixture"}}}"#,
    );
    // When Kimi's project file is invalid, personal servers are disabled too. Their entries point
    // to the faulty file.
    f.home("repo/.kimi-code/mcp.json", "{");
    f.home(
        ".kimi-code/config.toml",
        "[workspace]\nrequire_trust = false\n",
    );
    let (snapshot, grant) = preview(&f, "repo");
    let personal = "~/.zcode/cli/config.json";
    for (tool, path, name, state, reason) in [
        (
            "zCode",
            personal,
            "docs",
            State::Selected,
            "Higher priority",
        ),
        (
            "zCode",
            personal,
            "model.main",
            State::Unconfirmed,
            "Runtime required",
        ),
        (
            "kimiCode",
            "~/.kimi-code/mcp.json",
            "docs",
            State::Disabled,
            "Invalid sibling",
        ),
    ] {
        let file = snapshot
            .report()
            .files
            .iter()
            .find(|f| f.path == path)
            .unwrap();
        let page = rules::project_view(
            snapshot.report(),
            &[],
            ToolId::try_from(tool.to_owned()).unwrap(),
            &grant.id(),
        )
        .unwrap()
        .0;
        let item = page
            .kinds
            .iter()
            .flat_map(|k| &k.items)
            .find(|i| i.name == name && i.file == file.id)
            .unwrap();
        assert!(
            matches!(&item.detail, Detail::Declaration(d) if d.state == state && d.reason.key() == reason)
        );
        assert!(
            page.diagnostics.iter().all(|d| d.source.file != item.file),
            "{:?}",
            page.diagnostics
        );
    }
}

#[test]
#[allow(clippy::disallowed_methods)]
fn personal_skill_links_share_identity_watch_both_ends_and_expire_after_retarget() {
    let f = Fixture::new();
    let body = "---\nname: shared\ndescription: Brief\n---\nshared content";
    let target = f.home(".codex/skills/shared/SKILL.md", body);
    f.home(".codex/config.toml", "");
    f.home(".config/opencode/opencode.json", "{}");
    f.home(".kimi-code/config.toml", "");
    let link = f.link(target.parent().unwrap(), ".kimi-code/skills/shared");
    f.link(target.parent().unwrap(), ".claude/skills/shared");
    let snapshot = scan(&f.roots);
    let report = snapshot.report();
    let source = report
        .files
        .iter()
        .find(|v| v.path == "~/.kimi-code/skills/shared/SKILL.md")
        .expect("Kimi linked skill");
    let relations = rules::setup_relations(report, &[]);
    let group = relations
        .sources
        .iter()
        .find(|g| g.real == source.real)
        .unwrap();
    for key in ["kimiCode", "openCode", "codex"] {
        assert!(
            group
                .entries
                .iter()
                .any(|e| e.tool == ToolId::try_from(key.to_owned()).unwrap()),
            "{key}"
        );
    }
    assert!(change_matters(&snapshot.watch_paths(), &link));
    assert!(change_matters(&snapshot.watch_paths(), &target));
    assert!(
        snapshot
            .read_file(&source.id)
            .unwrap()
            .text
            .contains("shared content")
    );
    std::fs::remove_file(link).unwrap();
    let other = f.home("other/SKILL.md", body);
    f.link(other.parent().unwrap(), ".kimi-code/skills/shared");
    assert!(snapshot.read_file(&source.id).is_err());
}

#[test]
#[allow(clippy::disallowed_methods)]
fn denied_directory_and_hard_links_keep_the_cause_local() {
    let f = Fixture::new();
    let secret = f.home("private/SKILL.md", "private");
    f.link(secret.parent().unwrap(), "repo/.kimi-code/skills/outside");
    f.home("repo/.kimi-code/AGENTS.md", "ok");
    std::fs::hard_link(secret, f.path("repo/.kimi-code/skills/alias.md")).unwrap();
    let (snapshot, grant) = preview(&f, "repo");
    let page = rules::project_view(
        snapshot.report(),
        &[],
        ToolId::try_from("kimiCode".to_owned()).unwrap(),
        &grant.id(),
    )
    .unwrap()
    .0;
    for (ending, reason) in [
        ("outside", "Link outside authorized scope"),
        ("alias.md", "Multiple hard links"),
        ("AGENTS.md", "Declared here"),
    ] {
        let file = snapshot
            .report()
            .files
            .iter()
            .find(|v| v.path.ends_with(ending))
            .unwrap_or_else(|| panic!("missing {ending}"));
        let item = page
            .kinds
            .iter()
            .flat_map(|k| &k.items)
            .find(|i| i.file == file.id)
            .unwrap();
        assert!(
            matches!(&item.detail, Detail::Declaration(d) if d.reason.key() == reason),
            "{:?}",
            item.detail
        );
        if ending != "AGENTS.md" {
            assert!(page.diagnostics.iter().any(|d| d.source.file == item.file
                && matches!(
                    d.reason,
                    layerglass_core::model::DiagnosticReason::Reference { .. }
                )));
        }
    }
    assert!(!change_matters(
        &snapshot.watch_paths(),
        &f.path("private/SKILL.md")
    ));
}

#[test]
fn codex_desktop_requires_bundle_identity_and_never_supplies_a_cli_version() {
    let f = Fixture::new();
    desktop(&f, "ChatGPT", "com.openai.codex", "26.1218.51550");
    let snapshot = scan(&f.roots);
    let evidence = snapshot
        .installations()
        .iter()
        .find(|h| h.name == "Codex")
        .unwrap();
    assert!(evidence.installed);
    assert_eq!(evidence.clients.len(), 1);
    assert!(evidence.clients[0].desktop);
    assert_eq!(
        evidence.clients[0].version.as_deref(),
        Some("26.1218.51550")
    );
    let tool = snapshot
        .report()
        .tools
        .iter()
        .find(|t| t.id == ToolId::Codex)
        .unwrap();
    assert_eq!(tool.status, layerglass_core::model::ToolStatus::Installed);
    assert_eq!(tool.version, None);
}

#[test]
fn codex_desktop_uses_the_version_of_the_command_line_it_carries() {
    let f = Fixture::new();
    desktop(&f, "ChatGPT", "com.openai.codex", "26.1218.51550");
    let manifest = "Applications/ChatGPT.app/Contents/Resources/codex-cli/codex-package.json";
    for (text, expected) in [
        (
            r#"{"layoutVersion": 1, "version": "0.180.0-alpha.5.1"}"#,
            Some("0.180.0-alpha.5.1"),
        ),
        (r#"{"layoutVersion": 1}"#, None),
        ("not json", None),
    ] {
        f.system(manifest, text);
        let snapshot = scan(&f.roots);
        let mut tools = snapshot.report().tools.iter();
        let tool = tools.find(|tool| tool.id == ToolId::Codex).unwrap();
        assert_eq!(tool.version.as_deref(), expected, "{text}");
        let mut found = snapshot.installations().iter();
        let client = &found.find(|h| h.name == "Codex").unwrap().clients[0];
        assert_eq!(client.version.as_deref(), Some("26.1218.51550"));
        assert_eq!(client.cli_version.as_deref(), expected);
    }
}

#[test]
fn chatgpt_or_codex_name_alone_cannot_identify_codex() {
    let f = Fixture::new();
    desktop(&f, "ChatGPT", "com.openai.chat", "26.1");
    desktop(&f, "Codex", "example.other", "26.2");
    let snapshot = scan(&f.roots);
    assert!(
        !snapshot
            .installations()
            .iter()
            .find(|h| h.name == "Codex")
            .unwrap()
            .installed
    );
}

#[test]
fn codex_client_choice_isolates_homebrew_and_desktop_evidence() {
    let f = Fixture::new();
    desktop(&f, "Codex", "com.openai.codex", "26.1218.51550");
    f.system("opt/homebrew/Caskroom/codex/0.177.3/bin/codex", "fixture");
    let snapshot = scan(&f.roots);
    let clients = &snapshot
        .installations()
        .iter()
        .find(|h| h.name == "Codex")
        .unwrap()
        .clients;
    assert_eq!(clients.len(), 2);
    assert_eq!(clients[0].channel, "Homebrew");
    assert!(clients[1].desktop);
    assert_eq!(
        snapshot
            .report()
            .tools
            .iter()
            .find(|t| t.id == ToolId::Codex)
            .unwrap()
            .version
            .as_deref(),
        Some("0.177.3")
    );
    for client in clients {
        let expected = if client.desktop {
            None
        } else {
            Some("0.177.3")
        };
        let chosen = layerglass_core::scan_for_clients(
            &f.roots,
            Arc::new(NoPreferences),
            None,
            &[(ToolId::Codex, client.id.clone())].into(),
            |headings| {
                assert_eq!(
                    headings
                        .iter()
                        .find(|h| h.id == ToolId::Codex)
                        .unwrap()
                        .version
                        .as_deref(),
                    expected
                );
            },
        );
        assert_eq!(
            chosen
                .installations()
                .iter()
                .find(|h| h.name == "Codex")
                .unwrap()
                .clients[0]
                .id,
            client.id
        );
        assert_eq!(
            chosen
                .report()
                .tools
                .iter()
                .find(|t| t.id == ToolId::Codex)
                .unwrap()
                .version
                .as_deref(),
            expected
        );
    }
}

#[test]
fn unchecked_opencode_providers_are_only_declared_and_trash_is_ignored() {
    let f = Fixture::new();
    f.home(".config/opencode/opencode.json", r#"{"provider":{}}"#);
    for path in [
        ".claude/skills/.trash/demo/SKILL.md",
        ".config/opencode/skills/demo/SKILL.md",
    ] {
        f.home(path, "---\nname: demo\n---\n");
    }
    let snapshot = scan(&f.roots);
    let tool = ToolId::try_from("openCode".to_owned()).unwrap();
    let page = &snapshot
        .report()
        .tools
        .iter()
        .find(|t| t.id == tool)
        .unwrap()
        .setups[0];
    let found: Vec<_> = page
        .kinds
        .iter()
        .flat_map(|k| &k.items)
        .filter_map(|item| match &item.detail {
            Detail::Declaration(d) => Some((
                item.name.as_str(),
                d.category.key(),
                d.state.key(),
                d.reason.key(),
            )),
            _ => None,
        })
        .collect();
    assert_eq!(
        found,
        [
            ("demo", "Skills", "Selected", "Declared here"),
            ("provider", "Providers", "Declared", "Loading not checked"),
        ]
    );
}

#[cfg(unix)]
#[test]
fn codex_prefers_versioned_cli_then_unknown_cli_before_desktop() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    desktop(&f, "ChatGPT", "com.openai.codex", "26.1218.51550");
    let path = f.home(".local/bin/codex", "fixture");
    #[expect(
        clippy::disallowed_methods,
        reason = "only sets the execute bit on the command fixture in the temporary home directory without running it"
    )]
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    for (channel, version) in [("CLI", None), ("Homebrew", Some("0.177.3"))] {
        if version.is_some() {
            f.system("opt/homebrew/Caskroom/codex/0.177.3/bin/codex", "fixture");
        }
        let snapshot = scan(&f.roots);
        let clients = &snapshot
            .installations()
            .iter()
            .find(|h| h.name == "Codex")
            .unwrap()
            .clients;
        assert_eq!(clients[0].channel, channel);
        assert_eq!(clients[0].version.as_deref(), version);
        assert!(clients.last().unwrap().desktop);
        assert_eq!(
            clients
                .iter()
                .filter(|c| !c.desktop && c.version.is_none())
                .count(),
            1
        );
    }
}
