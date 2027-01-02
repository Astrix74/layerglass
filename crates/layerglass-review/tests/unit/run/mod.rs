#![allow(clippy::disallowed_methods, clippy::disallowed_types)]
#![cfg(unix)]

mod acceptance;
mod clients;
#[cfg(target_os = "macos")]
mod environment;
mod failures;
pub(crate) mod programs;

use super::{Cancel, Job};
use layerglass_core::agents::{
    Agent, AgentCommand, Answer, Argument, Launch, OutputReader, Progress, RunFailure, Task,
    TaskKind,
};
use layerglass_core::model::{FailureReason, StepKind, ToolId};
use programs::{assert_gone, executable, run};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};
use tempfile::TempDir;

struct Script;

impl AgentCommand for Script {
    fn program(&self, client: &Path) -> Option<PathBuf> {
        Some(client.to_owned())
    }

    fn launch(&self, task: &Task<'_>, home: Option<&Path>, servers: &[String]) -> Launch {
        let mut launch = Launch::default();
        launch.remove_environment.push("TEST_HOME");
        if let Some(home) = home {
            launch.environment.push(("TEST_HOME", home.into()));
        }
        launch.prompt_on_stdin = task.kind == TaskKind::Change;
        if !launch.prompt_on_stdin {
            launch.arguments = vec![
                Argument::SchemaFile,
                Argument::File {
                    name: "agent.json",
                    text: "definition".into(),
                },
                Argument::Prompt,
                Argument::Schema,
                Argument::Text(servers[0].clone().into()),
            ];
        }
        launch
    }

    fn reader(&self, _: TaskKind) -> Box<dyn OutputReader> {
        Box::new(Lines::default())
    }
}

#[derive(Default)]
struct Lines(String);
impl OutputReader for Lines {
    fn line(&mut self, line: &str) -> Option<Progress> {
        if let Some(title) = line.strip_prefix("progress ") {
            return Some(Progress {
                kind: StepKind::Read,
                title: title.into(),
                edited: vec![],
            });
        }
        self.0 = if line.len() > 1024 {
            line.len().to_string()
        } else {
            line.to_owned()
        };
        None
    }

    fn finish(self: Box<Self>, exit: Option<i32>, errors: &str) -> Result<Answer, RunFailure> {
        if exit != Some(0) || self.0 == "error" {
            Err(RunFailure {
                reason: FailureReason::Other,
                detail: errors.to_owned(),
            })
        } else {
            Ok(Answer { text: self.0 })
        }
    }
}

fn script(text: &str) -> (TempDir, Agent) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().canonicalize().unwrap();
    let program = home.join("demo script");
    executable(&program, text);
    let agent = Agent {
        program,
        tool: ToolId::Codex,
        home,
        default_home: false,
        places: Vec::new(),
        command: &Script,
        servers: vec!["$(touch unexpected)".into()],
    };
    (dir, agent)
}

fn job(agent: &Agent) -> Job<'_> {
    Job {
        agent,
        task: Task {
            kind: TaskKind::Change,
            folder: &agent.home,
            also: &[],
        },
        schema: Some("{}"),
        prompt: "hello world",
        limit: Duration::from_secs(15),
    }
}

fn execute(agent: &Agent) -> Result<Answer, RunFailure> {
    run(&job(agent), &Cancel::default(), &mut |_| {})
}

#[test]
fn passes_literal_arguments_and_private_files_and_removes_them_on_return() {
    for exit in [0, 1] {
        let (_dir, agent) = script(&format!(
            r#"
test "$TEST_HOME" = "$PWD"
test "$(cat "$1")" = "$4"
test "$(cat "$2")" = definition
test "$3" = 'hello world'
test "$5" = '$(touch unexpected)'
test -z "$(cat)"
printf 'progress %s\n' "$1" "$2"
printf done
exit {exit}"#
        ));
        let mut j = job(&agent);
        j.task.kind = TaskKind::Review;
        let mut paths = Vec::new();
        let result = run(&j, &Cancel::default(), &mut |p| {
            let file = PathBuf::from(p.title);
            for path in [&file, file.parent().unwrap()] {
                assert_eq!(fs::metadata(path).unwrap().permissions().mode() & 0o077, 0);
            }
            paths.push(file);
        });
        assert_eq!(result.is_ok(), exit == 0);
        assert_eq!(paths.len(), 2);
        assert!(paths.iter().all(|path| !path.parent().unwrap().exists()));
        assert!(!agent.home.join("unexpected").exists());
    }
}

#[test]
fn stdin_and_both_outputs_can_fill_before_the_first_read() {
    let (_dir, agent) = script(
        r#"
dd if=/dev/zero bs=1048576 count=2 >&2 2>/dev/null
dd if=/dev/zero bs=1048576 count=2 2>/dev/null
printf '\nprogress first\r\nprogress second\n'
wc -c | tr -d ' \n'
"#,
    );
    let prompt = "a".repeat(2000000);
    let mut j = job(&agent);
    j.prompt = &prompt;
    let mut steps = Vec::new();
    let caller = thread::current().id();
    let answer = run(&j, &Cancel::default(), &mut |p| {
        assert_eq!(thread::current().id(), caller);
        steps.push(p.title);
    })
    .unwrap();
    assert_eq!(answer.text, prompt.len().to_string());
    assert_eq!(steps, ["first", "second"]);
}

#[test]
fn stdout_limit_is_per_line_and_includes_an_unterminated_last_line() {
    let (_dir, agent) = script("dd if=/dev/zero bs=1048576 count=64 2>/dev/null\nprintf '\\nend'");
    assert_eq!(execute(&agent).unwrap().text, "end");
    executable(
        &agent.program,
        "dd if=/dev/zero bs=1048576 count=64 2>/dev/null\nprintf x",
    );
    assert_eq!(
        execute(&agent).unwrap_err().reason,
        FailureReason::Unreadable
    );
}

#[test]
fn only_the_stderr_tail_survives_both_exit_and_answer_failures() {
    for exit in [0, 7] {
        let (_dir, agent) = script(&format!(
            "printf lost >&2\ndd if=/dev/zero bs=1048576 count=2 >&2 2>/dev/null\nprintf last >&2\nprintf error\nexit {exit}"
        ));
        let result = execute(&agent).unwrap_err();
        assert_eq!(result.detail.len(), 65536);
        assert!(result.detail.ends_with("last"));
        assert!(!result.detail.contains("lost"));
    }
}

#[test]
fn a_silent_tool_with_blocked_stdin_receives_cancellation_within_a_second() {
    let (_dir, agent) = script(
        "trap 'echo stopped > stopped; exit 1' TERM\ntouch ready\nwhile :; do sleep 10; done",
    );
    let cancel = Cancel::default();
    let prompt = "x".repeat(1000000);
    let mut j = job(&agent);
    j.prompt = &prompt;
    thread::scope(|scope| {
        let task = scope.spawn(|| run(&j, &cancel, &mut |_| {}));
        let start = Instant::now();
        while !agent.home.join("ready").exists() {
            assert!(start.elapsed() < Duration::from_secs(4));
            thread::sleep(Duration::from_millis(10));
        }
        let start = Instant::now();
        cancel.cancel();
        assert_eq!(
            task.join().unwrap().unwrap_err().reason,
            FailureReason::Cancelled
        );
        assert!(start.elapsed() < Duration::from_secs(1));
        assert!(agent.home.join("stopped").exists());
    });
}

#[test]
fn silent_process_times_out_without_waiting_for_its_first_line() {
    let (_dir, agent) = script("exec sleep 30");
    let mut j = job(&agent);
    j.limit = Duration::from_millis(300);
    let start = Instant::now();
    assert_eq!(
        run(&j, &Cancel::default(), &mut |_| {}).unwrap_err().reason,
        FailureReason::TimedOut
    );
    assert!(start.elapsed() >= j.limit);
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[test]
fn cancellation_kills_a_ready_group_that_ignores_term_after_two_seconds() {
    let (_dir, agent) = script(
        "trap '' TERM\necho $$ > parent\nsleep 30 &\necho $! > child\necho progress ready\nwait",
    );
    let cancel = Cancel::default();
    let mut ready = None;
    let error = run(&job(&agent), &cancel, &mut |_| {
        ready = Some(Instant::now());
        cancel.cancel();
    })
    .unwrap_err();
    assert_eq!(error.reason, FailureReason::Cancelled);
    let elapsed = ready.unwrap().elapsed();
    assert!(elapsed >= Duration::from_secs(2));
    assert!(elapsed < Duration::from_secs(5));
    assert_gone(&agent.home.join("parent"));
    assert_gone(&agent.home.join("child"));
}

#[test]
fn normal_exit_stops_children_that_still_hold_the_pipes() {
    let (_dir, agent) = script("sleep 30 &\necho $! > child\nprintf done");
    assert_eq!(execute(&agent).unwrap().text, "done");
    assert_gone(&agent.home.join("child"));
}

#[test]
fn cancelled_jobs_never_start_and_spawn_errors_keep_the_reason() {
    let (_dir, agent) = script("touch started");
    let cancel = Cancel::default();
    cancel.cancel();
    assert_eq!(
        run(&job(&agent), &cancel, &mut |_| {}).unwrap_err().reason,
        FailureReason::Cancelled
    );
    assert!(!agent.home.join("started").exists());
    fs::set_permissions(&agent.program, fs::Permissions::from_mode(0o600)).unwrap();
    let error = execute(&agent).unwrap_err();
    assert_eq!(error.reason, FailureReason::Other);
    assert!(!error.detail.is_empty());
    fs::remove_file(&agent.program).unwrap();
    assert_eq!(execute(&agent).unwrap_err().reason, FailureReason::NotFound);
}

#[test]
fn npm_uses_its_own_node_without_inheriting_a_terminal_path() {
    let (_dir, mut agent) = script("exit 1");
    agent.default_home = true;
    agent.program = agent.home.join("lib/node_modules/@demo/cli/bin/cli.js");
    executable(
        &agent.home.join("bin/node"),
        "test -z \"$(printenv TEST_HOME || :)\"; printf node",
    );
    fs::create_dir_all(agent.program.parent().unwrap()).unwrap();
    fs::write(&agent.program, "#!/usr/bin/env node\n").unwrap();
    fs::set_permissions(&agent.program, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(execute(&agent).unwrap().text, "node");
}

#[test]
fn cancelling_from_progress_keeps_the_last_edit_and_removes_the_schema() {
    let (_dir, agent) = script(
        r#"
trap 'printf "progress edited\n"; exit 2' TERM
printf "progress %s\n" "$1"
while :; do :; done
"#,
    );
    let cancel = Cancel::default();
    let mut j = job(&agent);
    j.task.kind = TaskKind::Review;
    let mut seen = Vec::new();
    let failure = run(&j, &cancel, &mut |p| {
        seen.push(p.title);
        cancel.cancel();
    })
    .unwrap_err();
    assert_eq!(failure.reason, FailureReason::Cancelled);
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[1], "edited");
    assert!(!Path::new(&seen[0]).parent().unwrap().exists());
}

#[test]
fn repeated_group_cancellation_does_not_report_exiting_children_as_permission_errors() {
    let (_dir, agent) = script("sleep 10 &\nprintf 'progress started\\n'\nwait");
    for index in 0..100 {
        let cancel = Cancel::default();
        let result = run(&job(&agent), &cancel, &mut |_| cancel.cancel()).unwrap_err();
        assert_eq!(
            result.reason,
            FailureReason::Cancelled,
            "iteration {index}: {}",
            result.detail
        );
    }
}
