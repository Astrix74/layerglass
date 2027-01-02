//! Tests effective Codex configuration and file discovery through a normal scan to verify that all
//! consumers use the same layers.

use crate::fixtures::Fixture;
use layerglass_core::model::{Detail, HookOff, KindId, McpOff, Project, Setup, ToolId};
use layerglass_core::{Scan, change_matters, rules, scan};

fn setup(scan: &Scan) -> &Setup {
    &scan
        .report()
        .tools
        .iter()
        .find(|tool| tool.id == ToolId::Codex)
        .expect("Codex")
        .setups[0]
}

fn project<'a>(scan: &'a Scan, path: &str) -> &'a Project {
    setup(scan)
        .projects
        .iter()
        .find(|project| project.path.ends_with(path))
        .expect("project")
}

fn record(f: &Fixture, root: &str, extra: &str) {
    f.home(
        ".codex/config.toml",
        &format!(
            "{extra}\n[projects.\"{}\"]\ntrust_level = \"trusted\"\n",
            f.path(root).display()
        ),
    );
}

fn session(f: &Fixture, cwd: &str) {
    f.home(
        ".codex/archived_sessions/rollout-one.jsonl",
        &format!(
            r#"{{"type":"session_meta","payload":{{"cwd":"{}"}}}}"#,
            f.path(cwd).display()
        ),
    );
}

#[test]
fn nested_config_is_merged_consistently_for_details_switches_and_project_settings() {
    let f = Fixture::new();
    record(
        &f,
        "work/repo",
        "[mcp_servers.docs.env]\nUSER = \"user\"\nSAME = \"user\"",
    );
    f.home("work/repo/.git/HEAD", "ref: refs/heads/main\n");
    f.system("etc/codex/config.toml", "[mcp_servers.docs]\ncommand = \"server\"\nargs = [\"system\"]\n[mcp_servers.docs.env]\nKEEP = \"system\"\nSAME = \"system\"\n");
    f.home(
        "work/repo/.codex/config.toml",
        "[mcp_servers.docs]\nargs = [\"root\"]\n[features]\nhooks = false\n",
    );
    f.home("work/repo/sub/.codex/config.toml", "[mcp_servers.docs.env]\nSAME = \"near\"\n[[hooks.Stop]]\n[[hooks.Stop.hooks]]\ntype = \"command\"\ncommand = \"project-hook\"\n");
    session(&f, "work/repo/sub");
    let scan = scan(&f.roots);
    let project = project(&scan, "work/repo/sub");
    assert_eq!(project.trust, Some(true));
    let settings = project.settings.as_ref().expect("effective settings");
    let merged = settings
        .merged
        .iter()
        .find(|key| key.key == "mcp_servers")
        .expect("MCP tree");
    let leaf = |name: &str| {
        merged
            .value
            .as_ref()
            .unwrap()
            .entries
            .iter()
            .find(|entry| entry.name.as_deref() == Some(name))
            .expect("leaf")
    };
    assert_eq!(leaf("command").text, "server");
    for (name, expected) in [("KEEP", "system"), ("USER", "user"), ("SAME", "near")] {
        let value = leaf(name);
        let id = &value.written.as_ref().expect("source").file;
        let meta = scan
            .report()
            .files
            .iter()
            .find(|file| file.id == *id)
            .expect("file");
        if let Some(secret) = value.secret {
            assert_eq!(value.text, "••••••••");
            assert_eq!(
                scan.reveal_secret(id, secret, &meta.revision)
                    .expect("reveal"),
                expected
            );
        } else {
            assert_eq!(value.text, expected);
        }
    }
    assert_eq!(leaf("env").count, 3);
    assert!(leaf("env").written.is_none());
    let source = |name: &str| {
        let id = &leaf(name).written.as_ref().expect("source").file;
        scan.report()
            .files
            .iter()
            .find(|file| file.id == *id)
            .expect("file")
            .path
            .as_str()
    };
    assert!(source("command").ends_with("etc/codex/config.toml"));
    assert!(source("SAME").ends_with("sub/.codex/config.toml"));
    let kinds = rules::effective_kinds(setup(&scan), project);
    let servers = &kinds
        .iter()
        .find(|kind| kind.id == KindId::CodexMcp)
        .expect("MCP")
        .items;
    let active: Vec<_> = servers
        .iter()
        .filter_map(|item| match &item.detail {
            Detail::McpServer(server) if server.off.is_none() => Some(server),
            _ => None,
        })
        .collect();
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].command.as_deref(), Some("server root"));
    let written_in = |source: &Option<layerglass_core::model::McpTransportSource>| {
        let id = &source.as_ref().expect("written elsewhere").file;
        let file = scan.report().files.iter().find(|file| file.id == *id);
        file.expect("file").path.as_str()
    };
    assert!(written_in(&active[0].inherited_transport).ends_with("etc/codex/config.toml"));
    assert!(written_in(&active[0].inherited_arguments).ends_with("repo/.codex/config.toml"));
    assert_eq!(active[0].env.as_ref().expect("env").count, 3);
    assert!(
        servers
            .iter()
            .filter_map(|item| match &item.detail {
                Detail::McpServer(server) => server.off,
                _ => None,
            })
            .all(|off| off == McpOff::Overridden)
    );
    let hooks = &kinds
        .iter()
        .find(|kind| kind.id == KindId::CodexHooks)
        .expect("hooks")
        .items;
    assert!(hooks.iter().all(
        |item| matches!(&item.detail, Detail::Hook(hook) if hook.off == Some(HookOff::FeatureOff))
    ));
    assert_eq!(
        settings
            .merged
            .iter()
            .find(|key| key.key == "features.hooks")
            .expect("switch")
            .value
            .as_ref()
            .unwrap()
            .text,
        "false"
    );
    assert!(change_matters(
        &scan.watch_paths(),
        &f.path("work/repo/.codex/config.toml")
    ));
}

#[test]
fn custom_markers_select_configuration_layers_while_project_trust_uses_the_git_root() {
    let f = Fixture::new();
    record(&f, "work/repo", "project_root_markers = [\".anchor\"]");
    f.home("work/repo/.anchor", "");
    f.home("work/repo/.codex/config.toml", "model = \"root\"\n");
    f.home("work/repo/sub/AGENTS.md", "# Child\n");
    session(&f, "work/repo/sub");
    let first = scan(&f.roots);
    let child = project(&first, "work/repo/sub");
    assert_eq!(child.trust, None);
    assert_eq!(
        child
            .settings
            .as_ref()
            .expect("settings")
            .merged
            .iter()
            .find(|key| key.key == "model")
            .expect("model")
            .value
            .as_ref()
            .unwrap()
            .text,
        "root"
    );
    record(&f, "work/repo", "project_root_markers = []");
    f.home("work/repo/.git/HEAD", "ref: refs/heads/main\n");
    let second = scan(&f.roots);
    let child = project(&second, "work/repo/sub");
    assert_eq!(child.trust, Some(true));
    assert!(
        !child
            .settings
            .as_ref()
            .expect("settings")
            .merged
            .iter()
            .any(|key| key.key == "model")
    );
}

#[test]
fn instructions_share_a_raw_byte_budget_and_fallback_names_stay_in_their_folder() {
    let f = Fixture::new();
    record(
        &f,
        "work/repo",
        "project_doc_max_bytes = 8\nproject_doc_fallback_filenames = [\"../outside.md\", \"guide.md\"]",
    );
    f.home(".codex/AGENTS.md", "# Global does not use project bytes\n");
    f.home("work/repo/.git/HEAD", "ref: refs/heads/main\n");
    f.home("work/repo/AGENTS.md", "R\r\n");
    f.home("work/repo/sub/guide.md", "中x\n# Beyond budget\n");
    f.home("work/repo/sub/leaf/AGENTS.md", "# Not loaded\n");
    f.home("work/outside.md", "# Outside\n");
    session(&f, "work/repo/sub/leaf");
    let scan = scan(&f.roots);
    let project = project(&scan, "work/repo/sub/leaf");
    let instructions = project
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::CodexInstructions)
        .expect("instructions");
    assert_eq!(
        instructions
            .items
            .iter()
            .map(|item| item.name.as_str())
            .collect::<Vec<_>>(),
        ["AGENTS.md", "guide.md", "AGENTS.md"]
    );
    assert_eq!(instructions.items[1].lines.expect("read lines").to, 1);
    assert!(
        matches!(&instructions.items[1].detail, Detail::Memory(memory) if memory.hint.is_none())
    );
    assert!(
        matches!(&instructions.items[2].detail, Detail::Memory(memory) if memory.off == Some(layerglass_core::model::MemoryOff::ByteLimit))
    );
    let leaf = scan
        .report()
        .files
        .iter()
        .find(|file| file.path.ends_with("leaf/AGENTS.md"))
        .expect("inactive file");
    assert!(
        project
            .files
            .iter()
            .find(|entry| entry.file == leaf.id)
            .expect("listed")
            .idle
    );
    assert!(
        !scan
            .report()
            .files
            .iter()
            .any(|file| file.path.ends_with("outside.md"))
    );
    assert!(change_matters(
        &scan.watch_paths(),
        &f.path("work/repo/sub/guide.md")
    ));
    let watches = scan.watch_paths();
    assert!(change_matters(
        &watches,
        &f.path("work/repo/sub/leaf/guide.md")
    ));
    assert!(!change_matters(
        &watches,
        &f.path("work/repo/sub/leaf/README.md")
    ));
}

#[test]
fn a_blank_project_override_shadows_its_directory_and_leaves_the_budget_for_children() {
    let f = Fixture::new();
    f.home(
        ".codex/config.toml",
        "project_doc_max_bytes = 4\nproject_doc_fallback_filenames = [\"guide.md\"]\n",
    );
    f.home("work/repo/.git/HEAD", "ref: refs/heads/main\n");
    f.home("work/repo/AGENTS.override.md", " \r\n");
    f.home("work/repo/AGENTS.md", "base");
    f.home("work/repo/guide.md", "also shadowed");
    f.home("work/repo/sub/AGENTS.md", "leaf");
    session(&f, "work/repo/sub");
    let scan = scan(&f.roots);
    let project = project(&scan, "work/repo/sub");
    let kind = project
        .kinds
        .iter()
        .find(|k| k.id == KindId::CodexInstructions)
        .unwrap();
    let [item] = kind.items.as_slice() else {
        panic!("only the child's instructions should apply")
    };
    let file = scan
        .report()
        .files
        .iter()
        .find(|f| f.id == item.file)
        .unwrap();
    assert!(file.path.ends_with("sub/AGENTS.md"));
    assert!(matches!(&item.detail, Detail::Memory(memory) if memory.off.is_none()));
    for name in ["AGENTS.override.md", "AGENTS.md", "guide.md"] {
        let path = format!("work/repo/{name}");
        let file = scan
            .report()
            .files
            .iter()
            .find(|f| f.path.ends_with(&path))
            .unwrap();
        assert!(
            project
                .files
                .iter()
                .find(|entry| entry.file == file.id)
                .unwrap()
                .idle
        );
    }
}

#[test]
fn archived_sessions_still_record_projects_without_reading_the_transcript_body() {
    let f = Fixture::new();
    f.home(".codex/config.toml", "");
    f.home("work/archived/README.md", "project");
    session(&f, "work/archived");
    f.home(
        ".codex/archived_sessions/other.jsonl",
        &format!(
            r#"{{"type":"session_meta","payload":{{"cwd":"{}"}}}}"#,
            f.path("work/ignored").display()
        ),
    );
    let scan = scan(&f.roots);
    let project = project(&scan, "work/archived");
    assert!(project.used);
    assert!(project.last_used.is_some());
    assert!(
        !scan
            .report()
            .files
            .iter()
            .any(|file| file.path.contains("archived_sessions"))
    );
    assert!(
        !setup(&scan)
            .projects
            .iter()
            .any(|project| project.path.ends_with("ignored"))
    );
}

#[test]
fn project_switch_keeps_its_own_file_and_identifies_the_user_transport_declaration() {
    use layerglass_core::model::Source;
    let f = Fixture::new();
    record(
        &f,
        "work/repo",
        "[mcp_servers.local]\ncommand='server'\n[mcp_servers.remote]\nurl='https://example.invalid'\n[mcp_servers.replaced]\ncommand='user-server'\n[mcp_servers.conflict]\ncommand='stdio-server'\n",
    );
    f.home("work/repo/.git/HEAD", "ref: refs/heads/main\n");
    f.home("work/repo/.codex/config.toml", "[mcp_servers.local]\nenabled=false\n[mcp_servers.remote]\nenabled=false\n[mcp_servers.replaced]\ncommand='project-server'\n[mcp_servers.conflict]\nurl='https://example.invalid'\n");
    session(&f, "work/repo");
    let scan = scan(&f.roots);
    let kind = |kind: &&layerglass_core::model::Kind| kind.id == KindId::CodexMcp;
    let user = setup(&scan).kinds.iter().find(kind).unwrap();
    let project = project(&scan, "work/repo");
    let scope = project.kinds.iter().find(kind).unwrap();
    for name in ["local", "remote", "replaced", "conflict"] {
        let original = user.items.iter().find(|i| i.name == name).unwrap();
        let item = scope.items.iter().find(|i| i.name == name).unwrap();
        let Detail::McpServer(server) = &item.detail else {
            panic!("MCP")
        };
        assert_eq!(item.source, Source::Project);
        assert_ne!(item.file, original.file);
        if matches!(name, "local" | "remote") {
            let inherited = server.inherited_transport.as_ref().unwrap();
            assert_eq!(inherited.source, Source::User);
            assert_eq!(inherited.file, original.file);
            assert_eq!(inherited.item, original.id);
            assert!(server.inherited_arguments.is_none());
            assert_eq!(server.off, Some(McpOff::Disabled));
        } else {
            assert!(server.inherited_transport.is_none());
        }
    }
}

#[test]
fn project_file_status_uses_the_winning_layer_and_every_active_reference() {
    let f = Fixture::new();
    record(&f, "work/repo", "project_doc_max_bytes = 0");
    f.home("work/repo/.git/HEAD", "ref: refs/heads/main\n");
    let older = f.home("work/repo/base.md", "first");
    let winner = f.home("work/repo/sub/AGENTS.md", "second");
    f.home(
        "work/repo/.codex/config.toml",
        &format!("model_instructions_file = {older:?}\n"),
    );
    f.home(
        "work/repo/sub/.codex/config.toml",
        &format!("model_instructions_file = {winner:?}\n"),
    );
    session(&f, "work/repo/sub");
    let data = scan(&f.roots);
    let p = project(&data, "work/repo/sub");
    let files = rules::effective_files(setup(&data), p);
    for (name, idle) in [("base.md", true), ("AGENTS.md", false)] {
        let source = data
            .report()
            .files
            .iter()
            .find(|file| file.path.ends_with(name))
            .unwrap();
        assert_eq!(
            files.iter().find(|f| f.file == source.id).unwrap().idle,
            idle,
            "{name}"
        );
    }
}
