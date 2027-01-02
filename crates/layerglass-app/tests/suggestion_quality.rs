//! Asks the real Claude Code to review fictional sessions and checks whether it makes the expected
//! suggestions.
//!
//! Each case in `suggestion_quality/cases/` specifies the sessions, rules, and expected results.
//! The test follows the app's own workflow from scanning and preparing material to starting the
//! tool and checking its response. It uses this Mac's Claude Code login and quota, so it's skipped
//! by default. For comparison, run the suite before and after changing the review instructions.
//!
//! `cargo test --locked -p layerglass-app --test suggestion_quality -- --ignored --nocapture`
//!
//! | Environment variable | Purpose |
//! |---|---|
//! | `QUALITY_CASES` | Runs only the cases in this comma-separated list. |
//! | `QUALITY_RUNS` | Runs per case. Defaults to one. Use at least three per version to compare. |
//! | `QUALITY_MODEL` | The model to use. Defaults to `claude-sonnet-5-6`. |
//! | `QUALITY_OUTPUT` | Prompts, replies and suggestions. Default `target/suggestion-quality/`. |
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

#[path = "suggestion_quality/score.rs"]
mod score;
#[path = "suggestion_quality/story.rs"]
mod story;
mod test_mac;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use layerglass_app::SessionReading;
use layerglass_core::project_id;
use layerglass_review::model::{ReviewPlace, RunState, Suggestion};
use story::Case;
use test_mac::Mac;

/// The number of concurrent reviews. The tool spends most of its time waiting for the service to
/// respond, so the local load is low.
const PARALLEL: usize = 6;

/// Uses the default value when the environment variable is unset.
fn setting(name: &str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.into())
}

/// Uses fictional homes for the cases and the real Claude Code login. The wrapper passes
/// `--setting-sources project` and saves the prompt and raw response.
fn install(mac: &Mac, output: &Path, model: &str) {
    let claude = std::env::split_paths(&std::env::var_os("PATH").expect("PATH"))
        .map(|dir| dir.join("claude"))
        .find(|path| path.is_file())
        .expect("Claude Code is not installed");
    let (claude, output) = (claude.display(), output.display());
    let script = mac.home(
        ".local/bin/claude",
        &format!(
            "#!/bin/sh\ncat > '{output}/prompt.txt'\n'{claude}' \"$@\" --setting-sources project --model '{model}' \
             < '{output}/prompt.txt' > '{output}/answer.jsonl'\ncode=$?\ncat '{output}/answer.jsonl'\nexit $code\n"
        ),
    );
    fs::set_permissions(script, fs::Permissions::from_mode(0o755)).expect("executable");
}

/// Writes the files and sessions for a case, reviews all sessions, and returns the suggestions
/// awaiting a user decision.
fn review(case: &Case, output: &Path, model: &str) -> Result<Vec<Suggestion>, String> {
    let mac = Mac::new();
    install(&mac, output, model);
    mac.home(".claude/settings.json", "{}");
    case.write(&mac);
    let core = mac.core();
    let snapshot = core.scan().map_err(|e| format!("{e:?}"))?;
    let tool = &snapshot.report().tools[0];
    let place = ReviewPlace {
        tool: tool.id,
        setup: tool.setups[0].id.clone(),
        project: case
            .project
            .as_ref()
            .map(|name| project_id(&mac.path(name))),
    };
    let found = snapshot
        .sessions(
            place.setup.clone(),
            place.project.clone(),
            SessionReading::new(),
        )
        .map_err(|e| format!("{e:?}"))?;
    let sessions: Vec<_> = found.rows().into_iter().map(|row| row.id).collect();
    if sessions.len() != case.sessions.len() {
        return Err(format!("{} sessions were listed", sessions.len()));
    }
    let improve = core.improve().map_err(|e| format!("{e:?}"))?;
    improve
        .review(snapshot, found, place.clone(), sessions)
        .map_err(|e| format!("{e:?}"))?;
    while improve.busy() {
        std::thread::sleep(Duration::from_millis(200));
    }
    let state = improve.state(place);
    if let Some(RunState::Failed { reason, detail }) = state.runs.first().map(|run| &run.state) {
        return Err(format!("{reason:?} {detail}"));
    }
    Ok(state.suggestions)
}

#[test]
#[ignore = "uses the local Claude Code login and quota. Run separately when changing the review instructions"]
fn suggestions_match_what_each_story_calls_for() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/suggestion_quality/cases");
    let wanted = setting("QUALITY_CASES", "");
    let model = setting("QUALITY_MODEL", "claude-sonnet-5-6");
    let runs: usize = setting("QUALITY_RUNS", "1").parse().expect("QUALITY_RUNS");
    assert!(runs > 0, "QUALITY_RUNS must be at least 1");
    let output = std::env::var_os("QUALITY_OUTPUT").map_or_else(
        || Path::new(env!("CARGO_TARGET_TMPDIR")).with_file_name("suggestion-quality"),
        PathBuf::from,
    );
    let mut cases = story::all(&folder);
    if !wanted.is_empty() {
        cases.retain(|case| wanted.split(',').any(|name| name == case.name));
    }
    assert!(!cases.is_empty(), "no case matches QUALITY_CASES");
    let jobs: Vec<_> = (1..=runs)
        .flat_map(|run| cases.iter().map(move |case| (case, run)))
        .collect();
    let next = AtomicUsize::new(0);
    let results = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..PARALLEL.min(jobs.len()) {
            scope.spawn(|| {
                while let Some(&(case, run)) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let folder = output.join(&case.name).join(run.to_string());
                    fs::create_dir_all(&folder).expect("output folder");
                    let shown = review(case, &folder, &model);
                    let problems = match &shown {
                        Ok(suggestions) => score::problems(case, suggestions),
                        Err(error) => vec![format!("the review failed: {error}")],
                    };
                    let report =
                        score::report(case, shown.as_deref().unwrap_or_default(), &problems);
                    fs::write(folder.join("result.md"), report).expect("result");
                    println!(
                        "{} {} #{run} {}",
                        if shown.is_err() {
                            "FAIL"
                        } else if problems.is_empty() {
                            "ok  "
                        } else {
                            "MISS"
                        },
                        case.name,
                        problems.join("; ")
                    );
                    results.lock().expect("results").push((
                        &case.name,
                        run,
                        shown.map(|_| problems.is_empty()),
                    ));
                }
            });
        }
    });
    let results = results.into_inner().expect("results");
    println!("\n{model}, {}", output.display());
    let mut weak = Vec::new();
    let mut failed = Vec::new();
    let mut total = 0;
    let mut passed = true;
    for case in &cases {
        let mut score = Score::default();
        for (name, run, result) in &results {
            if *name != &case.name {
                continue;
            }
            score.record(result);
            if let Err(error) = result {
                failed.push(format!("{name} #{run}: {error}"));
            }
        }
        passed &= score.passes();
        total += score.good;
        println!("{}/{runs}  {}  {}", score.good, case.name, case.checks);
        if score.below_target() {
            weak.push(case.name.as_str());
        }
    }
    println!(
        "{total}/{} runs gave what the story calls for",
        results.len()
    );
    assert!(
        passed,
        "reviews failed: {failed:?}\nbelow two in three: {weak:?}"
    );
}

#[derive(Default)]
struct Score {
    good: usize,
    missed: usize,
    failed: usize,
}

impl Score {
    fn record(&mut self, result: &Result<bool, String>) {
        match result {
            Ok(true) => self.good += 1,
            Ok(false) => self.missed += 1,
            Err(_) => self.failed += 1,
        }
    }

    fn below_target(&self) -> bool {
        self.good * 3 < (self.good + self.missed) * 2
    }

    fn passes(&self) -> bool {
        self.failed == 0 && !self.below_target()
    }
}

#[test]
fn two_good_answers_allow_a_miss_but_never_a_failed_review() {
    for (third, passes) in [(Ok(false), true), (Err("failed".into()), false)] {
        let mut score = Score::default();
        for result in [Ok(true), Ok(true), third] {
            score.record(&result);
        }
        assert_eq!(score.passes(), passes);
    }
}
