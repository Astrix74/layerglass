//! Compares suggestions with the expected results in each case using fixed criteria alone. No other
//! model scores them.

use layerglass_review::model::{PlannedFile, Reach, Suggestion};
use serde_json::to_value;

use crate::story::{Case, Expected};

/// Lists deviations from the expected results. An empty list means the run met the requirements.
pub fn problems(case: &Case, shown: &[Suggestion]) -> Vec<String> {
    let mut left: Vec<_> = shown.iter().collect();
    let mut problems = Vec::new();
    for expected in &case.expect {
        // Match the suggestion by its evidence first, then check the remaining fields so we can
        // pinpoint the mismatch.
        let Some(index) = left
            .iter()
            .position(|item| expected.quotes.iter().any(|text| quoted(item, text)))
        else {
            problems.push(format!("nothing about “{}”", expected.quotes[0]));
            continue;
        };
        problems.extend(differences(expected, left.remove(index)));
    }
    problems.extend(left.iter().map(|item| format!("extra “{}”", item.title)));
    problems
}

/// Checks whether the evidence quotes this passage.
fn quoted(item: &Suggestion, text: &str) -> bool {
    item.quotes.iter().any(|quote| quote.text.contains(text))
}

/// Returns the files to edit in the recommended scope.
fn files(item: &Suggestion) -> &[PlannedFile] {
    match item.recommended {
        Reach::Project => &item.project_files,
        Reach::Global => &item.global_files,
    }
}

/// Checks the reason, scope, project, evidence, and files individually.
fn differences(expected: &Expected, item: &Suggestion) -> Vec<String> {
    let mut found = Vec::new();
    let cause = name(&item.cause);
    if !expected.cause.contains(&cause) {
        found.push(format!("cause {cause}"));
    }
    let reach = name(&item.recommended);
    if expected.reach != reach {
        found.push(format!("applies to {reach}"));
    }
    let project = item.project.as_ref().map(|project| project.name.as_str());
    if expected.project.is_some() && expected.project.as_deref() != project {
        found.push(format!("project {project:?}"));
    }
    for text in expected.quotes.iter().filter(|text| !quoted(item, text)) {
        found.push(format!("doesn’t quote “{text}”"));
    }
    for text in expected.not_quotes.iter().filter(|text| quoted(item, text)) {
        found.push(format!("quotes “{text}”"));
    }
    let planned = files(item);
    if planned.is_empty() {
        found.push("changes no file".into());
    }
    let wanted = |path: &str| expected.files.iter().any(|file| matches(file, path));
    for file in planned.iter().filter(|file| !wanted(&file.path)) {
        found.push(format!("changes {}", file.path));
    }
    found
}

/// Matches either spelling the tool may use, `~` or the full path to the temporary home folder.
fn matches(wanted: &str, path: &str) -> bool {
    let personal = wanted.strip_prefix("~/");
    let path = match personal {
        Some(_) => path
            .split_once("/home/")
            .map_or_else(|| path.trim_start_matches("~/"), |(_, inside)| inside),
        None => path.trim_start_matches("./"),
    };
    let wanted = personal.unwrap_or(wanted);
    if wanted.ends_with('/') {
        path.starts_with(wanted)
    } else {
        path == wanted
    }
}

/// Returns the JSON name of a reason or scope.
fn name(value: &impl serde::Serialize) -> String {
    to_value(value)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// Produces a report for a human reader. Fixed criteria can't tell whether a suggestion is clearly
/// written, so someone needs to read it.
pub fn report(case: &Case, shown: &[Suggestion], problems: &[String]) -> String {
    let mut text = format!("# {}\n\n{}\n\n", case.name, case.checks);
    for problem in problems {
        text += &format!("- MISS: {problem}\n");
    }
    for item in shown {
        let project = item.project.as_ref().map_or("—", |project| &project.name);
        text += &format!(
            "\n## {}\n\n{} · {} · {project}\n\n{}\n",
            item.title,
            name(&item.cause),
            name(&item.recommended),
            item.why
        );
        if let Some(open) = &item.unverified {
            text += &format!("\nUnverified: {open}\n");
        }
        for quote in &item.quotes {
            text += &format!("\n> {}\n", quote.text.replace('\n', "\n> "));
        }
        for (place, files) in [
            ("project", &item.project_files),
            ("global", &item.global_files),
        ] {
            for file in files {
                text += &format!("\n**{place}: {}**\n\n{}\n", file.path, file.change);
            }
        }
    }
    text
}
