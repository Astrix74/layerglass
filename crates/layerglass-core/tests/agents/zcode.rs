#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::*;
use layerglass_core::model::{FailureReason, StepKind};

fn agent(f: &Fixture) -> Agent {
    f.home(".zcode/cli/config.json", "{}");
    f.system("Applications/ZCode.app/Contents/Info.plist",r#"<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleExecutable</key><string>ZCode</string></dict></plist>"#);
    executable(f.system("Applications/ZCode.app/Contents/MacOS/ZCode", ""));
    let cli = executable(f.system(
        "Applications/ZCode.app/Contents/Resources/glm/zcode.cjs",
        "",
    ));
    let s = scan(&f.roots);
    let agent = s.agent(&setup(&s, ToolId { code: 4 }).id, None).unwrap();
    assert_eq!(agent.program, cli);
    agent
}

#[test]
fn isolates_cli_settings_while_keeping_the_bundled_and_personal_model_sources() {
    let f = Fixture::new();
    let agent = agent(&f);
    let private = agent
        .command
        .private_home(&agent.program, &agent.home)
        .unwrap();
    assert_eq!(private.settings, ".zcode/cli/config.json");
    let settings: serde_json::Value = serde_json::from_str(private.text).unwrap();
    for field in ["plugins", "hooks"] {
        assert_eq!(settings[field]["enabled"], false);
    }
    assert_eq!(settings["features"]["mcp"], false);
    let env: std::collections::HashMap<_, _> = private.environment.into_iter().collect();
    assert_eq!(env["ZCODE_DATA_BASE_DIR"], f.roots.home.as_os_str());
    assert_eq!(
        env["ZCODE_PERSONAL_PROVIDER_CONFIG_FILE"],
        agent.home.join("v2/provider_config.json")
    );
    assert!(
        Path::new(&env["ZCODE_BUILTIN_PROVIDER_CONFIG_FILE"])
            .ends_with("ZCode.app/Contents/Resources/config/provider/zcode-builtin.json")
    );
    for (kind, mode) in [(TaskKind::Review, "plan"), (TaskKind::Change, "edit")] {
        let opts = launch(&agent, kind, &[]);
        assert_eq!(arg(&opts, "--mode"), &mode.into());
        assert_eq!(arg(&opts, "--prompt"), &Argument::Prompt);
        let Argument::Text(names) = arg(&opts, "--disallowed-tools") else {
            panic!()
        };
        let names: Vec<_> = names.to_str().unwrap().split(',').collect();
        assert!(names.contains(&"Bash") && names.contains(&"Agent"));
        for tool in ["Write", "Edit"] {
            assert_eq!(names.contains(&tool), kind == TaskKind::Review);
        }
    }
}

#[test]
fn scheduled_operations_precede_the_final_result_and_errors_win() {
    let f = Fixture::new();
    let agent = agent(&f);
    let mut r = agent.command.reader(TaskKind::Change);
    let p=r.line(r#"{"type":"tool.updated","payload":{"kind":"scheduled","toolName":"Edit","input":{"file_path":"AGENTS.md"}}}"#).unwrap();
    assert_eq!(p.kind, StepKind::Edit);
    assert_eq!(p.edited, [PathBuf::from("AGENTS.md")]);
    r.line(r#"{"type":"turn.completed","payload":{"response":"interim"}}"#);
    r.line(r#"{"type":"result","response":"done"}"#);
    assert_eq!(r.finish(Some(0), "").unwrap().text, "done");
    let mut r = agent.command.reader(TaskKind::Review);
    r.line(r#"{"type":"turn.failed","payload":{"error":{"attribution":{"reason":"auth_failed"},"message":"denied","stack":"private"}}}"#);
    let error = r.finish(Some(0), "").unwrap_err();
    assert_eq!(error.reason, FailureReason::SignedOut);
    assert_eq!(error.detail, "denied");
}
