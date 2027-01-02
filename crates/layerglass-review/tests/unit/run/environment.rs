#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::*;

fn login(agent: &Agent, rc: &str, cancel: &Cancel, limit: Duration) -> Result<Answer, RunFailure> {
    fs::write(agent.home.join(".zshrc"), rc).unwrap();
    let base = [
        ("HOME".into(), agent.home.clone().into()),
        ("SHELL".into(), "/bin/zsh".into()),
    ]
    .into();
    crate::run::run_in(&job(agent), cancel, &mut |_| {}, base, limit)
}

#[test]
fn only_framed_login_environment_reaches_the_tool_and_selected_home_wins() {
    let (_dir, mut agent) = script(
        r#"
test "$SERVICE" = 'one=two
three'
test "${PATH%%:*}" = "$HOME/node/bin"
printf '%s' "${TEST_HOME-unset}"
"#,
    );
    let rc = r#"
echo 'SERVICE=wrong'
echo 'startup noise' >&2
export TEST_HOME=unselected SERVICE='one=two
three'
export PATH="$HOME/node/bin:$PATH"
"#;
    let invoke = |agent: &Agent| {
        login(agent, rc, &Cancel::default(), Duration::from_secs(2))
            .unwrap()
            .text
    };
    assert_eq!(invoke(&agent), agent.home.to_string_lossy());
    agent.default_home = true;
    assert_eq!(invoke(&agent), "unset");
}

#[test]
fn failed_or_hung_login_uses_the_minimal_environment_without_disclosing_startup_output() {
    let (_dir, agent) = script(r#"test "$HOME" = "$PWD"; printf '%s' "${SERVICE-fallback}""#);
    for action in ["exit 42", "sleep 30"] {
        let rc = format!("export SERVICE=private; echo private >&2; {action}");
        let start = Instant::now();
        let answer = login(&agent, &rc, &Cancel::default(), Duration::from_millis(250)).unwrap();
        assert_eq!(answer.text, "fallback");
        assert!(start.elapsed() < Duration::from_secs(3));
    }
}

#[test]
fn cancelling_during_login_does_not_start_the_tool() {
    let (_dir, agent) = script("touch started");
    let cancel = Cancel::default();
    let start = Instant::now();
    thread::scope(|scope| {
        scope.spawn(|| {
            thread::sleep(Duration::from_millis(120));
            cancel.cancel();
        });
        let error = login(&agent, "sleep 30", &cancel, Duration::from_secs(10)).unwrap_err();
        assert_eq!(error.reason, FailureReason::Cancelled);
    });
    assert!(start.elapsed() < Duration::from_secs(1));
    assert!(!agent.home.join("started").exists());
}

#[test]
fn program_sees_the_task_folder_without_login_shell_state() {
    let (_dir, agent) = script("");
    let mut j = job(&agent);
    let folder = agent.home.join("project");
    j.task.folder = &folder;
    let vars = ["PWD", "OLDPWD", "SHLVL", "_"]
        .map(|key| (key.into(), agent.home.clone().into()))
        .into();
    let command = crate::run::command::Attachments::default()
        .prepare(&j, vars)
        .unwrap();
    assert_eq!(command.get_current_dir(), Some(folder.as_path()));
    let env: Vec<_> = command
        .get_envs()
        .filter_map(|(k, v)| Some((k, v?)))
        .collect();
    assert_eq!(
        env,
        [
            (std::ffi::OsStr::new("PWD"), folder.as_os_str()),
            (std::ffi::OsStr::new("TEST_HOME"), agent.home.as_os_str())
        ]
    );
}
