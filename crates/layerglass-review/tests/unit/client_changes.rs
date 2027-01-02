#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::*;
use crate::run::tests::programs::{TOOLS, client};

fn editor(name: &str) -> String {
    let (check, done) = match name {
        "opencode" => (
            r#"printf '%s' "$OPENCODE_CONFIG_CONTENT" | grep -Fq '"write":"allow"'"#,
            r#"{"type":"text","part":{"text":"changed"}}
{"type":"step_finish","part":{"reason":"stop"}}"#,
        ),
        "zcode" => (
            r#"test "$3" = --mode && test "$4" = edit"#,
            r#"{"type":"result","response":"changed"}"#,
        ),
        "kimi" => (
            r#"grep -Fxq 'tools: Read, Grep, Glob, Edit, Write' "$6""#,
            r#"{"role":"assistant","content":"changed"}"#,
        ),
        "openclaw" => (
            r#"printf '%s' "$*" | grep -Fq '"allow":["read","write","edit","apply_patch"]'"#,
            r#"{"ok":true,"status":"ok","final":"changed"}"#,
        ),
        "agy" => (
            r#"printf '%s' "$*" | grep -Fq '"agentMode":"accept-edits"'"#,
            r#"{"event":"result","result":{"status":"SUCCESS","response":"changed"}}"#,
        ),
        _ => unreachable!(),
    };
    format!(
        r#"
if [ "$1" = --prompt ]; then prompt="$2"; else prompt="$(cat)"; fi
printf '%s' "$prompt" | grep -Fq 'AGENTS.md'
{check}
test -f AGENTS.md
printf 'new' | dd of=AGENTS.md conv=notrunc bs=3 count=1 2>/dev/null
printf '%s\n' '{done}'
"#
    )
}

#[test]
fn opencode_zcode_kimi_openclaw_and_antigravity_can_apply_and_undo_in_both_folders() {
    for (name, code, settings) in TOOLS {
        if matches!(name, "claude" | "codex") {
            continue;
        }
        for reach in [Reach::Project, Reach::Global] {
            let (dir, agent) = client(name, code, settings, &editor(name));
            let home = &dir.path().canonicalize().unwrap().join("home");
            let mut req = request(home, "project", &["please use pnpm"]);
            req.agent = agent.clone();
            req.place.tool = agent.tool;
            req.place.setup = {
                let _scope = scope();
                layerglass_core::scan(&reading(home).roots)
                    .setup_of_folder(&agent.home)
                    .unwrap()
                    .to_owned()
            };
            let place = req.place.clone();
            let folder = match reach {
                Reach::Project => home.join("project"),
                Reach::Global => agent.home.clone(),
            };
            let path = folder.join("AGENTS.md");
            fs::write(&path, b"old\r\nkeep").unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
            let mut proposal = answer();
            proposal["suggestions"][0]["global_files"][0]["path"] =
                json!(agent.home.join("AGENTS.md"));
            let reviews = open(
                home,
                Arc::new(move |job, cancel, progress| {
                    if job.task.kind == TaskKind::Review {
                        return Ok(Answer {
                            text: proposal.to_string(),
                        });
                    }
                    run(job, cancel, progress)
                }),
            );
            reviews.review(req).unwrap();
            wait(|| !reviews.busy());
            let id = reviews.state(&place).suggestions.remove(0).id;
            reviews
                .accept_current(Acceptance {
                    suggestion: id.clone(),
                    reach,
                    agent,
                    folder,
                    own_files: vec![],
                })
                .unwrap();
            wait(|| !reviews.busy());
            let status = reviews.suggestion(&id).unwrap().status;
            assert!(
                matches!(status, SuggestionStatus::Changed { .. }),
                "{name} {reach:?}: {status:?}"
            );
            assert_file(&path, b"new\r\nkeep");
            assert!(reviews.undo(&id, Conflicts::Ask).unwrap().is_reopened());
            assert_file(&path, b"old\r\nkeep");
        }
    }
}
