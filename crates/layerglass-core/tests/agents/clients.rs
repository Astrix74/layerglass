#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::*;
use layerglass_core::{NoPreferences, scan_for_clients};
use std::sync::Arc;

fn desktop(f: &Fixture, name: &str, bundled: Option<&str>) -> Option<PathBuf> {
    let contents = format!("Applications/{name}.app/Contents");
    let identifier = if name == "ChatGPT" {
        "com.openai.codex"
    } else {
        "test.desktop"
    };
    f.system(
        &format!("{contents}/Info.plist"),
        &format!(
            r#"<?xml version="1.0"?><plist version="1.0"><dict>
        <key>CFBundleIdentifier</key><string>{identifier}</string>
        <key>CFBundleExecutable</key><string>{name}</string>
        </dict></plist>"#
        ),
    );
    executable(f.system(&format!("{contents}/MacOS/{name}"), ""));
    if name == "OpenClaw" {
        for file in [
            "lib/node_modules/openclaw/openclaw.mjs",
            "lib/libsqlite3.dylib",
        ] {
            f.system(&format!("{contents}/Resources/runtime/{file}"), "");
        }
    }
    bundled.map(|file| executable(f.system(&format!("{contents}/Resources/{file}"), "")))
}

fn standalone(f: &Fixture, name: &str) -> PathBuf {
    if name == "kimi" {
        let path = executable(f.home(".kimi-code/bin/kimi", ""));
        f.link(&path, ".local/bin/kimi");
        path
    } else {
        executable(f.home(&format!(".local/bin/{name}"), ""))
    }
}

#[test]
fn each_tool_uses_the_selected_command_or_another_installation_of_the_same_tool() {
    for tool in ToolId::supported() {
        let info = tool.descriptor().unwrap();
        let (app, settings, bundled) = match info.command {
            "claude" => ("Claude", "settings.json", None),
            "codex" => ("ChatGPT", "config.toml", Some("codex-cli/bin/codex")),
            "opencode" => ("OpenCode", "opencode.json", Some("opencode-cli")),
            "zcode" => ("ZCode", "cli/config.json", Some("glm/zcode.cjs")),
            "kimi" => ("Kimi Code", "config.toml", None),
            "openclaw" => ("OpenClaw", "openclaw.json", Some("runtime/bin/bun")),
            "agy" => ("Antigravity", "settings.json", None),
            name => panic!("missing client cases for {name}"),
        };
        for (has_app, has_cli) in [(true, true), (true, false), (false, true)] {
            let f = Fixture::new();
            f.home(
                &format!("{}/{settings}", info.root),
                if settings.ends_with("json") { "{}" } else { "" },
            );
            let app_program = has_app.then(|| desktop(&f, app, bundled)).flatten();
            let cli = has_cli.then(|| standalone(&f, info.command));
            let snapshot = scan(&f.roots);
            let id = &setup(&snapshot, tool).id;
            let clients = &snapshot
                .installations()
                .iter()
                .find(|i| i.name == info.name)
                .unwrap()
                .clients;
            let registered = has_app && !matches!(info.command, "claude" | "agy");
            assert_eq!(
                clients.len(),
                usize::from(registered) + usize::from(has_cli),
                "{app}"
            );
            let check = |scan: &Scan, expected: Option<&PathBuf>| {
                let agent = scan.agent(id, None);
                assert_eq!(
                    agent.as_ref().map(|a| &a.program),
                    expected,
                    "{app} desktop={has_app} cli={has_cli}"
                );
                if let Some(agent) = agent {
                    assert_eq!(agent.tool, tool);
                    assert_eq!(agent.home, f.path(info.root));
                    assert!(agent.default_home);
                }
            };
            let default = if tool == ToolId::Codex {
                cli.as_ref().or(app_program.as_ref())
            } else {
                app_program.as_ref().or(cli.as_ref())
            };
            check(&snapshot, default);
            for client in clients {
                let choice = [(tool, client.id.clone())].into();
                let selected =
                    scan_for_clients(&f.roots, Arc::new(NoPreferences), None, &choice, |_| {});
                if client.desktop {
                    check(&selected, app_program.as_ref().or(cli.as_ref()));
                } else {
                    check(&selected, cli.as_ref());
                }
            }
            if let Some(path) = app_program {
                fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
                check(&snapshot, cli.as_ref());
                fs::remove_file(path).unwrap();
                check(&snapshot, cli.as_ref());
            }
        }
    }
}

#[test]
fn a_missing_desktop_entry_keeps_the_selected_account_and_falls_back_in_scan_order() {
    let mut f = Fixture::new();
    desktop(&f, "ChatGPT", None);
    f.home(".codex/config.toml", "");
    let home = f.path("work-account");
    f.home(
        "work-account/config.toml",
        "[mcp_servers.work]\ncommand='work'",
    );
    f.home("work-account/AGENTS.md", "work rules");
    f.roots.added.push(home.clone());
    standalone(&f, "codex");
    executable(f.system("usr/local/bin/codex", ""));
    standalone(&f, "claude");
    let initial = scan(&f.roots);
    let clients = &initial
        .installations()
        .iter()
        .find(|i| i.name == "Codex")
        .unwrap()
        .clients;
    let desktop = clients.iter().find(|c| c.desktop).unwrap();
    let choice = [(ToolId::Codex, desktop.id.clone())].into();
    let selected = scan_for_clients(&f.roots, Arc::new(NoPreferences), None, &choice, |_| {});
    let ordered = &selected
        .installations()
        .iter()
        .find(|i| i.name == "Codex")
        .unwrap()
        .clients;
    assert_eq!(ordered.len(), 3);
    assert_eq!(ordered[0].id, desktop.id);
    let setup = selected.setup_of_folder(&home).unwrap();
    for client in &ordered[1..] {
        let agent = selected.agent(setup, None).unwrap();
        assert_eq!(f.roots.display(&agent.program), client.location);
        assert_eq!(agent.servers, ["work"]);
        assert_eq!(agent.home, home);
        assert!(!agent.default_home);
        assert!(
            selected
                .known(setup, None)
                .rules
                .iter()
                .any(|rule| rule.text == "work rules")
        );
        fs::remove_file(agent.program).unwrap();
    }
    assert!(selected.agent(setup, None).is_none());
}
