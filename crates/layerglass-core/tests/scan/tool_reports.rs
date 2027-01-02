#![cfg(unix)]
#![allow(clippy::disallowed_methods)]

#[path = "../tool_reports/cases.rs"]
mod cases;

use crate::fixtures::Fixture;
use layerglass_core::model::ToolId;
use layerglass_core::{NoPreferences, PreviewDirectory, rules, scan_for_clients};
use regex::Regex;
use serde_json::{Value, json};
use std::{collections::HashMap, fs, path::Path, sync::Arc};

/// The length of the temporary directory path when the report was saved, using the macOS default of
/// `/private/var/folders/…/T/.tmpXXXXXX`.
const SAVED_ROOT_LENGTH: usize = 67;

/// Some fixture files contain the full temporary directory path, so their sizes vary with its
/// length. Adjusts sizes to match the path length when the report was saved.
fn settle_sizes(f: &Fixture, root: &str, value: &mut Value) {
    if let (Some(path), Some(bytes)) = (value["path"].as_str(), value["bytes"].as_u64())
        && let Some(path) = path.strip_prefix("~/")
        && let Ok(text) = fs::read_to_string(f.path(path))
    {
        let count = text.matches(root).count();
        value["bytes"] = json!(bytes as usize - count * root.len() + count * SAVED_ROOT_LENGTH);
    }
    match value {
        Value::Array(items) => items.iter_mut().for_each(|v| settle_sizes(f, root, v)),
        Value::Object(fields) => fields.values_mut().for_each(|v| settle_sizes(f, root, v)),
        _ => {}
    }
}

fn stable(f: &Fixture, mut report: Value, mut context: Value) -> String {
    let root = f.roots.home.parent().unwrap().to_str().unwrap();
    settle_sizes(f, root, &mut report);
    settle_sizes(f, root, &mut context);
    // IDs are assigned in order of first appearance, so put the report first.
    let input = format!(r#"{{"report":{report},"context":{context}}}"#);
    assert!(!input.contains("fixture-private-key"));
    let input = input.replace(root, "<root>");
    let mut ids = HashMap::new();
    let pattern = Regex::new(r"\b([a-z])[0-9a-f]{16}(?:\.v[0-9a-f]{16})?\b").unwrap();
    let output = pattern.replace_all(&input, |cap: &regex::Captures<'_>| {
        let n = ids.len() + 1;
        ids.entry(cap[0].to_owned())
            .or_insert_with(|| format!("<{}{}>", &cap[1], n))
            .clone()
    });
    let mut data: Value = serde_json::from_str(&output).unwrap();
    // Sharing records sort by source hash. Changing the temporary directory changes the hashes'
    // lexicographic order. Preserve all ordering within the report itself.
    for scope in ["personal", "project"] {
        if let Some(sources) = data["context"][scope]
            .get_mut("sources")
            .and_then(Value::as_array_mut)
        {
            for source in &mut *sources {
                // Aliases for the same tool sort by file ID, which varies with the temporary path.
                // Reorder only those entries.
                let entries = source["entries"].as_array_mut().unwrap();
                for group in entries.chunk_by_mut(|a, b| a["tool"] == b["tool"]) {
                    group.sort_by_cached_key(Value::to_string);
                }
            }
            sources.sort_by_cached_key(Value::to_string);
        }
        if let Some(shared) = data["context"][scope]["shared"].as_array_mut() {
            shared.sort_by_cached_key(Value::to_string);
        }
    }
    serde_json::to_string_pretty(&data).unwrap() + "\n"
}

fn capture(case: &str) -> String {
    let mut f = Fixture::new();
    cases::prepare(&f, case);
    if matches!(case, "openclaw" | "all" | "kimi" | "zcode") {
        f.roots.added.push(f.path("broken"));
    }
    let preview = PreviewDirectory::open(&f.path("repo"), &f.roots).unwrap();
    let read = |clients| {
        scan_for_clients(
            &f.roots,
            Arc::new(NoPreferences),
            Some(&preview),
            clients,
            |_| {},
        )
    };
    let empty = HashMap::new();
    let scan = read(&empty);
    let report = scan.report();
    let mut alternate = HashMap::new();
    let mut clients = Vec::new();
    for (tool, installation) in report.tools.iter().zip(scan.installations()) {
        for setup in &tool.setups {
            assert_eq!(
                setup.login.is_some(),
                matches!(tool.id, ToolId::ClaudeCode | ToolId::Codex),
                "{}",
                installation.name
            );
        }
        if installation.installed {
            assert_eq!(installation.clients.len(), 2, "{}", installation.name);
            alternate.insert(tool.id, installation.clients[1].id.clone());
            for client in &installation.clients {
                clients.push(json!([
                    tool.id,
                    client.channel,
                    client.version,
                    client.desktop,
                    client.location
                ]));
            }
        }
    }
    assert_eq!(alternate.len(), if case == "all" { 7 } else { 1 });
    let second = read(&alternate);
    let (diagnostics, personal) = rules::setup_context(report, &[]);
    let mut project = None;
    let mut project_diagnostics = Vec::new();
    for tool in &report.tools {
        if let Some((config, relations)) = rules::project_view(report, &[], tool.id, &preview.id())
        {
            project = Some(relations);
            project_diagnostics.push(json!([tool.id, config.diagnostics]));
        }
    }
    if case == "all" {
        assert!(!personal.sources.is_empty());
        assert!(diagnostics.iter().any(|d| !d.diagnostics.is_empty()));
    }
    // Check access to file contents as well as the report. Credentials for additional tools are
    // parsed only when opened.
    let mut masked = Vec::new();
    for file in &report.files {
        if let Ok(view) = scan.read_file(&file.id) {
            assert!(!view.text.contains("fixture-private-key"), "{}", file.path);
            if view.text.contains('•') || file.secrets > 0 {
                masked.push(&file.path);
            }
        }
    }
    assert!(!masked.is_empty(), "{case}");
    stable(
        &f,
        json!(report),
        json!({
            "clients": clients, "alternate": second.report(), "masked":masked,
            "diagnostics": diagnostics, "personal": personal, "project": project,
            "projectDiagnostics": project_diagnostics,
        }),
    )
}

#[test]
fn seven_tools_and_their_shared_sources_match_the_original_reports() {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/tool_reports");
    for case in cases::CASES.iter().map(|c| c.0).chain(["all"]) {
        let actual = capture(case);
        let path = directory.join(format!("{case}.json"));
        if std::env::var("LAYERGLASS_UPDATE_REPORTS").as_deref() == Ok("1") {
            fs::write(&path, &actual).unwrap();
        }
        let expected = fs::read_to_string(&path).unwrap();
        if actual != expected {
            let line = actual
                .lines()
                .zip(expected.lines())
                .take_while(|(a, b)| a == b)
                .count();
            panic!(
                "{case}: line {} expected {:?}, got {:?}",
                line + 1,
                expected.lines().nth(line),
                actual.lines().nth(line)
            );
        }
    }
}

#[test]
fn a_project_keeps_only_the_personal_items_that_read_differently_there() {
    let f = Fixture::new();
    cases::prepare(&f, "all");
    let preview = PreviewDirectory::open(&f.path("repo"), &f.roots).unwrap();
    let scan = scan_for_clients(
        &f.roots,
        Arc::new(NoPreferences),
        Some(&preview),
        &HashMap::new(),
        |_| {},
    );
    for tool in &scan.report().tools {
        for setup in &tool.setups {
            for project in &setup.projects {
                for item in &project.restated {
                    assert!(
                        !setup.kinds.iter().flat_map(|k| &k.items).any(|i| i == item),
                        "{} {}",
                        layerglass_core::tool_name(tool.id),
                        item.name
                    );
                }
            }
        }
    }
}
