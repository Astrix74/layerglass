use layerglass_app::agent_login;
use layerglass_core::agents::LoginMethod;
use layerglass_core::model::ToolId;

#[test]
fn sign_in_help_matches_the_selected_tool() {
    for (code, command) in [
        (1, "claude auth login"),
        (2, "codex login"),
        (3, "opencode auth login"),
        (5, "kimi login"),
        (6, "openclaw models auth login"),
        (7, "agy login"),
    ] {
        assert_eq!(
            agent_login(ToolId { code }),
            Some(LoginMethod::Terminal {
                command: command.into()
            })
        );
    }
    assert_eq!(agent_login(ToolId { code: 4 }), Some(LoginMethod::OpenApp));
    assert_eq!(agent_login(ToolId { code: 999 }), None);
}
