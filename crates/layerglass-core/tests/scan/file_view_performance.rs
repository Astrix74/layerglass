#![allow(clippy::disallowed_methods)]

use crate::fixtures::Fixture;
use layerglass_core::{rules, scan, search};
use std::time::{Duration, Instant};

const SAMPLES: usize = 30;

fn verify(label: &str, mut samples: Vec<Duration>, budget_ms: u64) {
    assert_eq!(samples.len(), SAMPLES);
    samples.sort_unstable();
    let at = |p: usize| samples[(p * SAMPLES).div_ceil(100) - 1];
    println!(
        "{label}, {SAMPLES} samples, P50 {:?}, P95 {:?}, limit {budget_ms} ms",
        at(50),
        at(95)
    );
    if !cfg!(debug_assertions) {
        assert!(
            at(95) <= Duration::from_millis(budget_ms),
            "{label} P95 exceeded the budget"
        );
    }
}

#[test]
#[ignore = "time separately with cargo test --release --test scan file_view_performance:: -- --ignored --nocapture --test-threads=1"]
fn annotated_file_and_shared_project_timings() {
    for separator in [",", ",\n"] {
        let f = Fixture::new();
        let fields = (0..10_000)
            .map(|i| format!(r#""field{i}":"测😀{i}""#))
            .collect::<Vec<_>>()
            .join(separator);
        let body = format!("{{{fields}}}");
        f.home(".claude/settings.json", &body);
        let s = scan(&f.roots);
        let id = &s
            .report()
            .files
            .iter()
            .find(|m| m.name == "settings.json")
            .unwrap()
            .id;
        let mut previews = Vec::new();
        let mut samples = Vec::new();
        // Use round zero to verify all content and warm up, then collect thirty independent
        // samples.
        for round in 0..=SAMPLES {
            let start = Instant::now();
            let preview = s.file_preview(id).unwrap().unwrap();
            if round > 0 {
                previews.push(start.elapsed());
            }
            assert!(!preview.is_empty() && body.starts_with(&preview));
            let start = Instant::now();
            let view = s.read_file(id).unwrap();
            if round > 0 {
                samples.push(start.elapsed());
            }
            assert_eq!(view.text, body);
            assert_eq!(view.marks.len(), 10_000);
        }
        verify(
            "10,000 fields, version check and first page of raw text",
            previews,
            100,
        );
        verify(
            &format!("{} lines, full annotation", body.lines().count()),
            samples,
            50,
        );
    }
    let f = Fixture::new();
    f.home("work/project/CLAUDE.md", "# Work");
    f.home(".claude.json", &serde_json::json!({"projects": {f.path("work/project").to_str().unwrap(): {"hasTrustDialogAccepted":true,"lastSessionId":"test"}}}).to_string());
    f.home(
        ".codex/config.toml",
        &format!(
            "[projects.{:?}]\ntrust_level = 'trusted'\n",
            f.path("work/project")
        ),
    );
    let mut existing = 0;
    for (count, scan_budget_ms) in [(250, 1000), (750, 3000)] {
        for index in existing..count {
            let dir = format!(".agents/skills/demo-{index}");
            f.home(
                &format!("{dir}/SKILL.md"),
                &format!("---\nname: demo-{index}\ndescription: Fixture\n---\n# Demo"),
            );
            f.link(&f.path(&dir), &format!(".claude/skills/demo-{index}"));
        }
        existing = count;
        let s = scan(&f.roots);
        let mut scans = Vec::new();
        for _ in 0..SAMPLES {
            let start = Instant::now();
            let fresh = scan(&f.roots);
            scans.push(start.elapsed());
            let fresh_report = fresh.report();
            assert_eq!(fresh_report.files.len(), s.report().files.len());
            let id = &fresh_report.tools[0].setups[0].projects[0].id;
            assert_eq!(
                rules::shared_with(fresh_report, &[], Some(id)).len(),
                count * 4
            );
        }
        verify(
            &format!("{count} shared skills, full rescan"),
            scans,
            scan_budget_ms,
        );
        let report = s.report();
        let mut searches = Vec::new();
        // Warm up with `demo-0` so the thirty measured search terms stay unchanged.
        for round in 0..=SAMPLES {
            let needle = format!("demo-{}", if round == 0 { 0 } else { count - round });
            let start = Instant::now();
            let query = search::read_query(&needle);
            let groups = search::search(
                report,
                &[],
                &query,
                &[],
                Some(report.tools[0].id),
                layerglass_core::model::Language::En,
            );
            if round > 0 {
                searches.push(start.elapsed());
            }
            assert!(
                groups
                    .iter()
                    .flat_map(|g| &g.results)
                    .any(|r| r.title.contains(&needle) && r.item.is_some())
            );
        }
        verify(
            &format!("{count} shared skills, name search across scopes"),
            searches,
            100,
        );
        let project = &report.tools[0].setups[0].projects[0];
        let mut samples = Vec::new();
        for round in 0..=SAMPLES {
            let start = Instant::now();
            let (_, relations) =
                rules::project_view(report, &[], report.tools[0].id, &project.id).unwrap();
            if round > 0 {
                samples.push(start.elapsed());
            }
            assert_eq!(relations.shared.len(), count * 4);
            assert_eq!(relations.sources.len(), count);
        }
        verify(
            &format!("{count} shared skills, project merge, diagnostics and relationship lookup"),
            samples,
            10,
        );
    }
}

#[test]
#[ignore = "time each stage of settings replacement in release mode on one thread to avoid interference from other timings"]
fn settings_replacement_stages() {
    use layerglass_core::model::ToolId;
    for count in [24, 250, 750] {
        let f = Fixture::new();
        f.home(".claude/settings.json", "{}");
        f.home(".claude/CLAUDE.md", "Sample");
        f.home(".codex/AGENTS.md", "Sample");
        f.home(".codex/config.toml", "model = \"gpt-5.5\"");
        f.home(
            ".claude.json",
            r#"{"mcpServers":{"trial":{"type":"http","url":"https://example.invalid/mcp"}}}"#,
        );
        for n in 1..=count {
            f.home(
                &format!(".claude/skills/sample-{n}/SKILL.md"),
                &format!("---\nname: sample-{n}\ndescription: Sample {n}\n---\n# {n}"),
            );
        }
        let mut prior = scan(&f.roots);
        let mut phases: [Vec<Duration>; 4] = Default::default();
        for round in 0..=SAMPLES {
            let broken = round % 2 == 0;
            f.home(".claude/replacement", if broken { "{" } else { "{}" });
            std::fs::rename(
                f.path(".claude/replacement"),
                f.path(".claude/settings.json"),
            )
            .unwrap();
            let start = Instant::now();
            let next = scan(&f.roots);
            let scanned = Instant::now();
            let watch = next.watch_paths();
            let watched = Instant::now();
            let change = rules::report_change(prior.report(), next.report(), &[]);
            let compared = Instant::now();
            let (scopes, _) = rules::setup_context(next.report(), &[]);
            let end = Instant::now();
            assert!(!watch.is_empty());
            assert!(change.named.iter().any(|file| file.name == "settings.json"));
            let scope = scopes
                .iter()
                .find(|s| s.tool == ToolId::ClaudeCode)
                .unwrap();
            assert_eq!(scope.facts.skills.len(), count);
            assert_eq!(!scope.diagnostics.is_empty(), broken);
            if round > 0 {
                for (times, elapsed) in phases.iter_mut().zip([
                    scanned - start,
                    watched - scanned,
                    compared - watched,
                    end - compared,
                ]) {
                    times.push(elapsed);
                }
            }
            prior = next;
        }
        for (name, mut times) in ["scan", "watch", "diff", "scope"].into_iter().zip(phases) {
            times.sort_unstable();
            println!(
                "{count} Claude skills {name}: p50 {:?}, p95 {:?}",
                times[SAMPLES / 2 - 1],
                times[(SAMPLES * 95).div_ceil(100) - 1]
            );
        }
    }
}
