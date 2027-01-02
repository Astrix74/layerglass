//! Lists existing skills, commands, hooks, and rules so the tool can update them without creating
//! duplicates. If some items do not fit, report how many were omitted so the tool knows the list is
//! incomplete.

use layerglass_core::agents::Known;
use layerglass_core::mask;
use serde_json::json;

use super::{continued, excerpt, shorten};

/// The combined character limit for skills, commands, and hooks. This leaves room for rules and
/// sessions even with hundreds of skills installed.
const LIMIT: usize = 20_000;
/// Keep the description just long enough to explain what the item does.
const ABOUT: usize = 200;
/// The caller reserves this many characters for the headings of both lists and their counts of
/// omitted items combined.
pub(super) const HEADINGS: usize = 160;

/// Lists each skill, command, and hook on its own line with its kind, scope, location,
/// availability, and purpose. Project items come first. The total character count for all items
/// stays within `budget`.
pub(super) fn helpers(known: &Known, scope: impl Fn(&[String]) -> String, budget: usize) -> String {
    let mut rows: Vec<_> = known.helpers.iter().collect();
    rows.sort_by_key(|helper| helper.projects.is_empty());
    let rows = rows.into_iter().map(|helper| {
        let about = helper
            .about
            .as_deref()
            .map(|about| continued(&shorten(&mask(about), ABOUT, 0, ABOUT)));
        let row = json!({"kind":helper.kind,"name":mask(&helper.name),"scope":scope(&helper.projects),
            "path":mask(&helper.shown),"loads":helper.loads,"about":about});
        [format!("{row}\n")]
    });
    listed("Skills, commands and hooks:", rows, budget.min(LIMIT))
}

/// Lists each rule's location, scope, and load status followed by its full text. All items together
/// must fit within `budget` characters. If `whole` is false or the rules do not all fit, keep only
/// the beginning and end of long rules. If that still takes too much space, give just the location
/// so the tool can open the file itself.
pub(super) fn rules(
    known: &Known,
    scope: impl Fn(&[String]) -> String,
    budget: usize,
    whole: bool,
) -> String {
    let ways: Vec<_> = known
        .rules
        .iter()
        .map(|rule| {
            let text = mask(&rule.text);
            let row = json!({"path":mask(&rule.shown),"scope":scope(&rule.projects),
                "loads":rule.loads,"note":rule.note.as_deref().map(mask)});
            [
                format!("{row}\n{}\n", continued(&text)),
                format!("{row}\n{}\n", continued(&excerpt(&text))),
                format!("{row}\n(text left out)\n"),
            ]
        })
        .collect();
    // Count characters in the formatted output, including paths and indentation.
    let whole = whole
        && ways
            .iter()
            .map(|[full, ..]| full.chars().count())
            .sum::<usize>()
            <= budget;
    let rows = ways.into_iter().map(|[full, short, place]| {
        let first = if whole { full } else { short.clone() };
        [first, short, place]
    });
    listed("Rules:", rows, budget)
}

/// Writes items in order as space permits. Tries each item's formats in the order supplied and uses
/// the first that fits. Counts the item as omitted if none fit.
fn listed<const N: usize>(
    title: &str,
    rows: impl ExactSizeIterator<Item = [String; N]>,
    budget: usize,
) -> String {
    if rows.len() == 0 {
        return format!("{title} none\n");
    }
    let mut text = format!("{title}\n");
    let mut left = budget;
    let mut missing = 0;
    for ways in rows {
        let fits = ways.iter().find(|row| row.chars().count() <= left);
        match fits {
            Some(row) => {
                left -= row.chars().count();
                text.push_str(row);
            }
            None => missing += 1,
        }
    }
    if missing > 0 {
        text.push_str(&format!("{missing} more are not listed.\n"));
    }
    text
}
