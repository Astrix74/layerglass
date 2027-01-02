//! Rules replace @[label](path) with the referenced file's body before truncating by byte count.
//! Plain @path references don't insert text. See <https://antigravity.google/docs/rules/>.
use super::Entry;
use crate::format::markdown;
use crate::fs::paths;
use crate::model::declaration::{Category, Reason, Scope, State};
use crate::sources::{
    Discovery, Fact,
    references::{MAX_INCLUDES, Watch, permitted},
    text,
};
use regex::Regex;
use std::path::{Component, Path};
use std::sync::LazyLock;

const BYTES: usize = 24_000;
/// Referenced files may reside in these hidden directories. Other hidden directories aren't read.
const HIDDEN: &[&str] = &[".agents", ".agent", ".gemini"];
static INCLUDE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"@\[[^\]\r\n]*\]\(([^()\r\n]+)\)").expect("the rule reference regex should compile")
});

/// Calculates only the expanded byte count without assembling a new rule body.
pub(super) fn measure(scan: &mut Discovery<'_>, rule: &Entry, fact: &mut Fact) {
    match expanded(scan, rule) {
        Ok(size) if size > BYTES => fact.set(State::Selected, Reason::Truncated, None),
        Ok(_) => {}
        Err((reason, file)) => {
            scan.catalog.incomplete |= reason == Reason::IncompleteSource;
            fact.set(State::Unconfirmed, reason, file);
        }
    }
}

/// Counts each occurrence of a reference toward the size. Repeated references to a file use its
/// content from the current snapshot.
fn expanded(scan: &mut Discovery<'_>, rule: &Entry) -> Result<usize, (Reason, Option<usize>)> {
    let unread = (Reason::IncompleteSource, None);
    let raw = scan.source(rule.file).ok_or(unread)?;
    let mut size = raw.len();
    let mut references = Vec::new();
    for captures in INCLUDE.captures_iter(raw) {
        if references.len() == MAX_INCLUDES {
            return Err(unread);
        }
        size -= captures[0].len();
        references.push(captures[1].to_owned());
    }
    for path in references {
        let file = target(scan, rule, &path).ok_or(unread)?;
        let raw = scan
            .source(file)
            .ok_or((Reason::IncompleteSource, Some(file)))?;
        let body = body(raw);
        // The official documentation covers direct references only and doesn't specify whether
        // expansion is recursive. See <https://antigravity.google/docs/rules/>.
        if INCLUDE.is_match(body) {
            return Err((Reason::RuntimeRequired, Some(file)));
        }
        size += body.len();
    }
    Ok(size)
}

/// Skips YAML front matter and its closing delimiter line when present in a referenced file.
fn body(text: &str) -> &str {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Some(header) = markdown::header_range(text) else {
        return text;
    };
    text[header.end..]
        .split_once('\n')
        .map_or("", |(_, body)| body)
}

/// Project rules can't use parent directories, the home folder, absolute paths, or links outside
/// the allowed scope. Personal rules also follow read grants and credential restrictions. See
/// <https://github.com/google-antigravity/antigravity-cli/blob/d7c413c4/CHANGELOG.md#L340>.
fn target(scan: &mut Discovery<'_>, rule: &Entry, written: &str) -> Option<usize> {
    let scope = scan.catalog.files[rule.file].scope;
    let parent = scan.catalog.paths[rule.file].parent()?;
    let name = Path::new(written);
    if (rule.tier.in_project() || matches!(scope, Scope::Project | Scope::Parent))
        && (name.starts_with("~")
            || name
                .components()
                .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir)))
    {
        return None;
    }
    let root = match scope {
        Scope::Project => scan.project?,
        Scope::Parent => parent,
        _ if parent.starts_with(&scan.roots.home) => &scan.roots.home,
        _ => &scan.catalog.registry[rule.file].as_ref()?.root,
    };
    let path = scan.roots.resolve(written, parent);
    if !permitted(&path, root, HIDDEN) || text::sensitive(&path) {
        return None;
    }
    let real = paths::follow(&path)?;
    if !permitted(&real, root, HIDDEN) || text::sensitive(&real) {
        return None;
    }
    if let Some(file) = scan.catalog.paths.iter().position(|p| *p == path) {
        return (scan.catalog.registry[file].as_ref()?.stamp.real == real).then_some(file);
    }
    let root = root.to_path_buf();
    scan.watch_dynamic(&path, &root, Watch::File);
    let file = scan.catalog.files.len();
    let previous = (scan.scope, scan.root.clone());
    scan.layer(scope, root);
    scan.register(path, Category::Rules, None);
    scan.layer(previous.0, previous.1);
    if scan.catalog.registry.get(file)?.as_ref()?.stamp.real != real {
        return None;
    }
    scan.declared_by(file, rule.file);
    if scan.source(file).is_some() {
        let name = scan.catalog.entry_name(file);
        let included = Fact::new(
            Category::Rules,
            &name,
            State::Selected,
            Reason::IncludedFiles,
            None,
        );
        scan.record(file, included);
    } else {
        scan.incomplete_source(file);
    }
    Some(file)
}
