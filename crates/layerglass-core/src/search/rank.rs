//! Scores, orders, and groups search results. Each search term must match some text field of an
//! entry for that entry to qualify. The score averages the best match for each term, then adjusts
//! for the result type, whether it belongs to the tool on screen, and whether it's in use. Lines
//! found in files are scored separately, with a bonus for the user's own files. Each group shows
//! only its top few matches. The best result appears separately if it reaches `BEST_FROM`.
//!
//! The Swift search panel uses these groups. Match positions use AppKit's UTF-16 offsets.

use std::collections::{HashMap, HashSet};

use super::entries::Entry;
use super::matching::{match_until, utf16_hits};
use crate::model::{Found, GroupLabel, Query, ResultGroup, SearchResult, TextHit, ToolId};

/// Minimum field weight for matches on initials or letters in order. Names qualify and paths don't.
const LOOSE_FROM: f64 = 0.7;
/// Score for an entry listed without any search terms to match.
const LISTED: f64 = 0.5;
/// Small bonus for results from the tool on screen.
const NEARBY: f64 = 0.02;
/// Small penalty for inactive items. When items with the same name match equally well, the active
/// one ranks first so Return opens it. The penalty is smaller than [`NEARBY`] so items from the
/// tool on screen still come first.
const NOT_IN_USE: f64 = 0.01;
/// Score for a term outside the excerpt the reader core returns for a long line. The core has
/// already confirmed that every term occurs in the full line.
const WORD_CUT_OFF: f64 = 0.62;
/// Weight of a match in a file line relative to a name match.
const LINE_FIELD: f64 = 0.5;
/// Bonus for lines in the user's own files over lines in plugin files.
const OWN_FILE: f64 = 0.1;
/// Minimum score for the best result to appear separately at the top.
const BEST_FROM: f64 = 0.55;
/// Maximum number of lines to show from a file when the file itself also matches.
const LINES_WHEN_FILE_FOUND: usize = 1;
/// Returns the group's position in the search panel. Every type of match needs its own position.
fn group_index(kind: Found) -> usize {
    match kind {
        Found::Project => 0,
        Found::Item => 1,
        Found::Kind => 2,
        Found::File => 3,
        Found::Line => 4,
        Found::Tool => 5,
    }
}

/// Adjusts scores by result type. Items carry the most weight and file lines the least.
fn type_weight(found: Found) -> f64 {
    match found {
        Found::Item => 1.0,
        Found::Project | Found::Kind | Found::Tool => 0.98,
        Found::File => 0.92,
        Found::Line => 0.7,
    }
}

/// Returns the maximum number of results to display in a group.
fn shown_count(found: Found) -> usize {
    match found {
        Found::Item => 8,
        Found::Project => 4,
        Found::Kind => 3,
        Found::File => 5,
        Found::Line => 6,
        Found::Tool => 2,
    }
}

/// Returns the group name.
fn label(found: Found) -> GroupLabel {
    match found {
        Found::Item => GroupLabel::Item,
        Found::Project => GroupLabel::Project,
        Found::Kind => GroupLabel::Kind,
        Found::Tool => GroupLabel::Tool,
        Found::File => GroupLabel::File,
        Found::Line => GroupLabel::Line,
    }
}

/// Sorts results by descending score, preserving the original order for ties.
fn best_first(results: &mut [SearchResult]) {
    results.sort_by(|a, b| b.score.total_cmp(&a.score));
}

/// Scores one entry. Returns `None` if the entry is outside the narrowed scope or at least one term
/// matches no field. `near` is the tool on screen.
pub(super) fn score_entry(
    entry: &Entry,
    query: &Query,
    near: Option<ToolId>,
    cancelled: &impl Fn() -> bool,
) -> Option<SearchResult> {
    let shown = &entry.result;
    if !query.tools.is_empty() && !query.tools.contains(&shown.tool) {
        return None;
    }
    let in_kinds =
        shown.found == Found::Item && shown.kind.is_some_and(|k| query.kinds.contains(&k));
    if !query.kinds.is_empty() && !in_kinds {
        return None;
    }
    if query.listing && shown.found != Found::Item {
        return None;
    }
    let mut sum = if query.terms.is_empty() { LISTED } else { 0.0 };
    let mut hits = Vec::new();
    for term in &query.terms {
        // Track the best field score for this term and the matching positions if it matches the
        // title.
        let mut best = 0.0;
        let mut best_hits = Vec::new();
        for (text, weight) in &entry.fields {
            if cancelled() {
                return None;
            }
            if text.is_empty() {
                continue;
            }
            let Some(found) = match_until(term, text, *weight >= LOOSE_FROM, cancelled) else {
                continue;
            };
            if found.score * weight > best {
                best = found.score * weight;
                best_hits = if *text == shown.title {
                    found.hits
                } else {
                    Vec::new()
                };
            }
        }
        if best == 0.0 {
            return None;
        }
        sum += best;
        hits.extend(best_hits);
    }
    let mean = if query.terms.is_empty() {
        sum
    } else {
        sum / query.terms.len() as f64
    };
    let nearby = if Some(shown.tool) == near {
        NEARBY
    } else {
        0.0
    };
    let unused = if entry.in_use { 0.0 } else { NOT_IN_USE };
    let mut result = shown.clone();
    result.score = mean * type_weight(shown.found) + nearby - unused;
    result.hits = utf16_hits(&result.title, &hits);
    Some(result)
}

/// Scores lines found by the reader core and returns the best first. The core has verified that
/// each line contains every term. For long lines it returns only an excerpt around a match, so
/// terms outside the excerpt still count. `line_of` converts a line to an unscored result or
/// returns `None` if the line has no visible page. `is_own` identifies the user's own files so
/// their lines get a bonus over otherwise equal matches from plugins.
pub(super) fn line_results(
    hits: &[TextHit],
    query: &Query,
    line_of: impl Fn(&TextHit) -> Option<SearchResult>,
    is_own: impl Fn(&str) -> bool,
    cancelled: &impl Fn() -> bool,
) -> Vec<SearchResult> {
    let mut out: Vec<SearchResult> = hits
        .iter()
        .take_while(|_| !cancelled())
        .filter_map(|hit| {
            let mut result = line_of(hit)?;
            let mut sum = 0.0;
            let mut found = Vec::new();
            for term in &query.terms {
                if cancelled() {
                    return None;
                }
                let matched = match_until(term, &result.title, false, cancelled);
                sum += matched.as_ref().map_or(WORD_CUT_OFF, |m| m.score) * LINE_FIELD;
                found.extend(matched.map(|m| m.hits).unwrap_or_default());
            }
            let mean = sum / query.terms.len().max(1) as f64;
            result.score = mean * type_weight(Found::Line);
            if is_own(&hit.file) {
                result.score += OWN_FILE;
            }
            result.hits = utf16_hits(&result.title, &found);
            Some(result)
        })
        .collect();
    best_first(&mut out);
    out
}

/// Keeps as many results per group as the interface can show, plus one for the separate "Best
/// match" section. Ties follow source order.
#[derive(Clone)]
pub(super) struct Ranked {
    /// The highest-scoring results in each group, stored in the order the interface displays the
    /// groups.
    groups: [Vec<SearchResult>; 6],
    /// The group and score of the best result. The first result wins ties.
    best: Option<(usize, f64)>,
    /// File IDs matched during the name search. The text search must limit duplicate lines even for
    /// files that didn't rank near the top.
    matched_files: HashSet<String>,
}

impl Ranked {
    /// Starts collecting candidates for this query. File lines come from the same snapshot.
    pub(super) fn new() -> Self {
        Self {
            groups: std::array::from_fn(|_| Vec::new()),
            best: None,
            matched_files: HashSet::new(),
        }
    }

    /// Sorts only the short list for this result type. Regardless of the number of matches, there's
    /// no full list to keep sorting after the input changes.
    pub(super) fn add(&mut self, result: SearchResult) {
        if result.found == Found::File
            && let Some(file) = &result.file
        {
            self.matched_files.insert(file.clone());
        }
        let index = group_index(result.found);
        let group = &mut self.groups[index];
        let limit = shown_count(result.found) + 1;
        let at = group.partition_point(|other| other.score >= result.score);
        if at < limit {
            if self.best.is_none_or(|(_, score)| result.score > score) {
                self.best = Some((index, result.score));
            }
            group.insert(at, result);
            group.truncate(limit);
        }
    }

    /// Merges text lines already sorted by score and returns the best match and result groups. For
    /// equal scores, text lines follow name matches.
    pub(super) fn finish(mut self, lines: Vec<SearchResult>) -> Vec<ResultGroup> {
        let mut per_file = HashMap::new();
        for line in lines {
            let Some(file) = &line.file else {
                continue;
            };
            if self.matched_files.contains(file) {
                let count = per_file.entry(file.to_owned()).or_insert(0);
                if *count >= LINES_WHEN_FILE_FOUND {
                    continue;
                }
                *count += 1;
            }
            self.add(line);
        }
        let mut groups = Vec::new();
        if let Some((index, score)) = self.best
            && score >= BEST_FROM
            && let Some(group) = self.groups.get_mut(index)
            && !group.is_empty()
        {
            groups.push(ResultGroup {
                label: GroupLabel::Best,
                results: vec![group.remove(0)],
            });
        }
        for mut results in self.groups {
            if let Some(kind) = results.first().map(|result| result.found) {
                results.truncate(shown_count(kind));
                groups.push(ResultGroup {
                    label: label(kind),
                    results,
                });
            }
        }
        groups
    }
}

#[cfg(test)]
#[path = "../../tests/unit/search/rank.rs"]
mod tests;
