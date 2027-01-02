#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::*;
use crate::run::tests::programs::{assert_gone, executable, run};
use layerglass_core::model::ToolId;
use serde_json::json;
use std::os::unix::fs::PermissionsExt;

fn simulated(home: &Path, tool: ToolId, script: &str) -> Request {
    let _scope = scope();
    let mut req = request(home, "project", &["please use pnpm"]);
    let name = if tool == ToolId::ClaudeCode {
        "claude"
    } else {
        "codex"
    };
    let program = home.join(".local/bin").join(name);
    executable(&program, script);
    if tool == ToolId::ClaudeCode {
        let sessions = home.join(".claude/projects/demo");
        fs::create_dir_all(&sessions).unwrap();
        fs::write(home.join(".claude/settings.json"), "{}").unwrap();
        let row = json!({"type":"user","cwd":home.join("project"),"timestamp":"2026-12-01T08:00:00Z",
            "message":{"role":"user","content":"please use pnpm"}});
        fs::write(sessions.join("11111111-aaaa.jsonl"), format!("{row}\n")).unwrap();
    }
    let scan = layerglass_core::scan(&reading(home).roots);
    let setup = &scan
        .report()
        .tools
        .iter()
        .find(|t| t.id == tool)
        .unwrap()
        .setups[0]
        .id;
    req.agent = scan.agent(setup, None).unwrap();
    assert_eq!(req.agent.program, program);
    req.place.tool = tool;
    req.place.setup = setup.clone();
    if tool == ToolId::ClaudeCode {
        let (list, rows) = scan
            .sessions(setup, None, Arc::new(JsonLines), &|| false)
            .unwrap();
        let mut session = list.open(&rows[0].id).unwrap();
        session.read(&|| false).unwrap();
        req.sessions[0].0.id = session.id().to_owned();
        req.sessions[0].1 = session;
    }
    req
}

fn script(tool: ToolId, project: &str, global: &str) -> String {
    let mut review = answer();
    let row = &mut review["suggestions"][0];
    row["project_files"][0]["path"] = json!(project);
    row["global_files"][0]["path"] = json!(global);
    let (read_flag, write_flag, response, done) = if tool == ToolId::ClaudeCode {
        (
            "--permission-mode dontAsk",
            "--permission-mode bypassPermissions",
            json!({"type":"result","subtype":"success","structured_output":review}).to_string(),
            json!({"type":"result","subtype":"success","result":"changed"}).to_string(),
        )
    } else {
        let output = |text: &str| {
            format!(
                "{}\n{}",
                json!({"type":"item.completed","item":{"type":"agent_message","text":text}}),
                json!({"type":"turn.completed"})
            )
        };
        (
            "--sandbox read-only",
            "default_permissions=\"layerglass\"",
            output(&review.to_string()),
            output("changed"),
        )
    };
    let global_rule = global.splitn(3, '/').nth(2).unwrap();
    format!(
        r#"
prompt="$(cat)"
case "$*" in
    *'{read_flag}'*)
        printf '%s' "$prompt" | grep -Fq '[1] please use pnpm'
        printf '%s\n' '{response}'
        exit 0 ;;
    *'{write_flag}'*) ;;
    *) exit 2 ;;
esac
printf '%s' "$prompt" | grep -Fq 'including changes the developer has not committed'
case "$PWD" in
    */project) file='{project}'; planned='{project}' ;;
    */.claude|*/.codex) file='{global_rule}'; planned='{global}' ;;
    *) exit 3 ;;
esac
printf '%s' "$prompt" | grep -Fq "\"path\":\"$planned\""
printf 'new' | dd of="$file" conv=notrunc bs=3 count=1 2>/dev/null
bin="$(dirname "$0")"
touch "$bin/edited"
while [ ! -f "$bin/continue" ]; do sleep 0.02; done
printf '%s\n' '{done}'
"#
    )
}

fn assert_file(path: &Path, bytes: &[u8]) {
    assert_eq!(fs::read(path).unwrap(), bytes);
    assert_eq!(
        fs::metadata(path).unwrap().permissions().mode() & 0o777,
        0o640
    );
}

#[test]
fn project_and_global_rules_round_trip_without_absorbing_another_edit() {
    for (tool, project, global) in [
        (
            ToolId::ClaudeCode,
            ".claude/rules/team.md",
            "~/.claude/CLAUDE.md",
        ),
        (
            ToolId::Codex,
            ".codex/rules/team.rules",
            "~/.codex/AGENTS.md",
        ),
    ] {
        for reach in [Reach::Project, Reach::Global] {
            let dir = tempfile::tempdir().unwrap();
            let home = &dir.path().canonicalize().unwrap();
            let req = simulated(home, tool, &script(tool, project, global));
            let agent = req.agent.clone();
            let place = req.place.clone();
            let local = home.join("project").join(project);
            let shared = home.join(global.strip_prefix("~/").unwrap());
            let before = b"old\r\nuncommitted user edit\r\nno trailing newline";
            for path in [&local, &shared] {
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, before).unwrap();
                fs::set_permissions(path, fs::Permissions::from_mode(0o640)).unwrap();
            }
            let (target, other, folder) = match reach {
                Reach::Project => (&local, &shared, home.join("project")),
                Reach::Global => (&shared, &local, agent.home.clone()),
            };
            let unrelated = folder.join("unrelated.md");
            fs::write(&unrelated, "before").unwrap();
            let reviews = open(home, Arc::new(run));
            reviews.review(req).unwrap();
            wait(|| !reviews.busy());
            assert_file(&local, before);
            assert_file(&shared, before);
            let id = reviews.state(&place).suggestions.remove(0).id;
            reviews
                .accept_current(Acceptance {
                    suggestion: id.clone(),
                    agent,
                    reach,
                    folder,
                    own_files: vec![unrelated.clone()],
                })
                .unwrap();
            let bin = home.join(".local/bin");
            wait(|| bin.join("edited").exists() || !reviews.busy());
            assert!(
                bin.join("edited").exists(),
                "{tool:?} {reach:?}: {:?}",
                reviews.suggestion(&id).unwrap().status
            );
            fs::write(&unrelated, "change by another editor").unwrap();
            fs::write(bin.join("continue"), "").unwrap();
            wait(|| !reviews.busy());
            assert!(matches!(
                reviews.suggestion(&id).unwrap().status,
                SuggestionStatus::Changed { .. }
            ));
            let follow_ups = reviews.state(&place).follow_ups;
            assert_eq!(follow_ups.len(), 1);
            assert_eq!(
                (&follow_ups[0].suggestion, follow_ups[0].sessions),
                (&id, 0)
            );
            assert_file(
                target,
                b"new\r\nuncommitted user edit\r\nno trailing newline",
            );
            assert_file(other, before);
            let changes = reviews.changes(&id).unwrap();
            assert_eq!(changes.len(), 1);
            assert!(changes[0].diff.contains("+new"));
            drop(reviews);
            let reopened = open(home, Arc::new(run));
            assert!(reopened.undo(&id, Conflicts::Ask).unwrap().is_reopened());
            assert_file(&local, before);
            assert_file(&shared, before);
            assert_eq!(fs::read(unrelated).unwrap(), b"change by another editor");
        }
    }
}

const WAIT_FOR_STOP: &str = r#"
cat >/dev/null
bin="$(dirname "$0")"
echo $$ > "$bin/parent"
sleep 30 &
echo $! > "$bin/child"
touch "$bin/ready"
wait
"#;

#[test]
fn dismiss_stop_exit_and_disabling_a_plan_reap_the_tool_and_its_child() {
    for action in ["dismiss", "stop", "exit", "disable"] {
        let temp = tempfile::tempdir().unwrap();
        let home = &temp.path().canonicalize().unwrap();
        let mut req = simulated(home, ToolId::Codex, WAIT_FOR_STOP);
        let p = req.place.clone();
        let reviews = open(home, Arc::new(run));
        let id = if action == "disable" {
            reviews
                .set_schedule(
                    &p,
                    Some(crate::model::Schedule {
                        hour: 5,
                        weekday: None,
                    }),
                    None,
                )
                .unwrap();
            reviews
                .work
                .store
                .write(|book, _| {
                    let plan = book.schedules.get_mut(&p).unwrap();
                    plan.last = 1;
                    plan.through = 1;
                    Ok(())
                })
                .unwrap();
            req.automatic = true;
            reviews
                .review_planned(&due(&reviews, &p), |_| Ok(req))
                .unwrap()
                .unwrap()
        } else {
            reviews.review(req).unwrap()
        };
        let bin = home.join(".local/bin");
        wait(|| bin.join("ready").exists());
        match action {
            "dismiss" | "disable" => {
                if action == "dismiss" {
                    reviews.dismiss(&id);
                } else {
                    reviews.set_schedule(&p, None, None).unwrap();
                }
                wait(|| !reviews.busy());
                assert!(reviews.state(&p).runs.is_empty());
            }
            "stop" => reviews.stop(),
            "exit" => drop(reviews),
            _ => unreachable!(),
        }
        assert_gone(&bin.join("parent"));
        assert_gone(&bin.join("child"));
    }
}

#[test]
fn exiting_during_a_change_reaps_the_group_and_keeps_the_edit_undoable() {
    let temp = tempfile::tempdir().unwrap();
    let home = &temp.path().canonicalize().unwrap();
    let tool = ToolId::Codex;
    let req = simulated(home, tool, &script(tool, "AGENTS.md", "~/.codex/AGENTS.md"));
    let agent = req.agent.clone();
    let place = req.place.clone();
    let folder = home.join("project");
    let file = folder.join("AGENTS.md");
    fs::write(&file, b"original\r\n").unwrap();
    let reviews = open(home, Arc::new(run));
    reviews.review(req).unwrap();
    wait(|| !reviews.busy());
    let id = reviews.state(&place).suggestions.remove(0).id;
    executable(
        &agent.program,
        &format!("printf changed > AGENTS.md\n{WAIT_FOR_STOP}"),
    );
    reviews
        .accept_current(Acceptance {
            suggestion: id.clone(),
            agent,
            reach: Reach::Project,
            folder,
            own_files: vec![],
        })
        .unwrap();
    let bin = home.join(".local/bin");
    wait(|| bin.join("ready").exists());
    drop(reviews);
    assert_gone(&bin.join("parent"));
    assert_gone(&bin.join("child"));
    let reopened = open(home, Arc::new(run));
    assert!(matches!(
        reopened.suggestion(&id).unwrap().status,
        SuggestionStatus::Failed {
            reason: FailureReason::Interrupted,
            ..
        }
    ));
    assert_eq!(fs::read(&file).unwrap(), b"changed");
    assert!(reopened.changes(&id).unwrap()[0].diff.contains("+changed"));
    assert!(reopened.undo(&id, Conflicts::Ask).unwrap().is_reopened());
    assert_eq!(fs::read(file).unwrap(), b"original\r\n");
}

#[path = "client_changes.rs"]
mod client_changes;
