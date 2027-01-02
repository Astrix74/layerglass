//! All files in `.agents/rules` load according to their front matter, including files named like
//! standalone instructions. Rules accumulate even when names match. See
//! <https://antigravity.google/docs/rules/>.
mod includes;

use super::header::{self, Reading};
use super::sources::{Entry, STANDALONE, Sources};
use super::standing::Standing;
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{At, Discovery, Fact, declarations::described};

/// Evaluates each rule.
pub(super) fn apply(scan: &mut Discovery<'_>, sources: &Sources, standing: &Standing) {
    let rules = sources
        .entries
        .iter()
        .filter(|entry| entry.kind == Category::Rules);
    for entry in rules {
        let file = entry.file;
        if scan.catalog.files[file].problem.is_some() {
            if scan.catalog.files[file].facts.is_empty() {
                scan.incomplete_source(file);
            }
            continue;
        }
        let mut fact = judge(scan, entry);
        if fact.state == State::Selected {
            standing.apply(&mut fact, sources, entry);
            if fact.state == State::Selected {
                includes::measure(scan, entry, &mut fact);
            }
        }
        entry.mark(&mut fact);
        if scan.record(file, fact).is_none() {
            return;
        }
    }
}

/// Uses front matter to determine when a rule loads. The displayed value shows the loading mode.
fn judge(scan: &mut Discovery<'_>, entry: &Entry) -> Fact {
    let file = entry.file;
    let name = scan.catalog.entry_name(file);
    let reading = header::read(scan, file);
    let standalone = STANDALONE.contains(&name.as_str())
        && (entry.plugin.is_some()
            || !scan.catalog.paths[file]
                .parent()
                .is_some_and(|dir| dir.ends_with(".agents/rules")));
    let mut fact = Fact::new(
        Category::Rules,
        &name,
        State::Selected,
        Reason::DeclaredHere,
        None,
    );
    let header = match reading {
        Reading::Present(header) => header,
        // These two file types need no front matter and load even if it's malformed.
        _ if standalone => return fact,
        Reading::Missing if name.eq_ignore_ascii_case("README.md") => {
            fact.set(State::Disabled, Reason::NotRead, None);
            return fact;
        }
        Reading::Missing => {
            fact.set(State::Invalid, Reason::InvalidDeclaration, None);
            fact.at = At::Line(1);
            return fact;
        }
        Reading::Invalid(line) => {
            fact.set(State::Invalid, Reason::InvalidDeclaration, None);
            fact.at = At::Line(line);
            return fact;
        }
        Reading::Unclear => {
            scan.catalog.incomplete = true;
            fact.set(State::Unconfirmed, Reason::IncompleteSource, None);
            return fact;
        }
    };
    let description = header
        .text("description")
        .or_else(|| header.text("summary"));
    scan.catalog.files[file].description = description.as_deref().and_then(described);
    if standalone {
        return fact;
    }
    let trigger = header.text("trigger");
    let (state, reason) = match trigger.as_deref() {
        Some("always_on") => (State::Selected, Reason::DeclaredHere),
        Some("model_decision") if header.text("description").is_some() => {
            (State::Selected, Reason::DeclaredHere)
        }
        // The documentation requires a description, but CLI validation only issues a warning.
        Some("model_decision") => (State::Unconfirmed, Reason::InvalidDeclaration),
        Some("glob") if header.text("globs").or(header.text("glob")).is_some() => {
            (State::Selected, Reason::DeclaredHere)
        }
        // Loads only on an `@` mention. The CLI doesn't support rule mentions.
        Some("manual") => (State::Disabled, Reason::NotRead),
        _ => (State::Invalid, Reason::InvalidDeclaration),
    };
    fact.set(state, reason, None);
    fact.at = At::Line(header.line("trigger").unwrap_or(1));
    if state != State::Invalid {
        fact.value = trigger;
    }
    fact
}
