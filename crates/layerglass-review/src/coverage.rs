//! Compares the initial sequence of messages in a session. Appending messages preserves existing
//! group numbers. Deleting, editing, or regrouping messages restarts the count from the current
//! read.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use serde::{Deserialize, Serialize};

use crate::Request;
use crate::model::{Quote, ReviewPlace, ReviewWindow, ReviewedSpan};
use crate::store::{Book, History};

/// Inclusive ranges sorted by group number. Consecutive groups share one entry.
#[derive(Clone, Default, Serialize, Deserialize, Debug, PartialEq, Eq)]
pub(crate) struct Groups(Vec<[u32; 2]>);

impl Groups {
    /// The caller appends groups in ascending order by number.
    fn push(&mut self, number: u32) {
        if let Some([_, end]) = self.0.last_mut()
            && end.checked_add(1) == Some(number)
        {
            *end = number;
        } else {
            self.0.push([number, number]);
        }
    }

    /// Combines ranges from successful reviews so the interface can query coverage without
    /// expanding long ranges.
    fn normalize(&mut self) {
        self.0.sort_unstable();
        let mut out: Vec<[u32; 2]> = Vec::new();
        for [start, end] in self.0.drain(..) {
            if let Some([_, last]) = out.last_mut()
                && start <= last.saturating_add(1)
            {
                *last = (*last).max(end);
            } else {
                out.push([start, end]);
            }
        }
        self.0 = out;
    }

    /// Coverage is complete only if each requested range fits entirely within one merged range.
    pub fn covers(&self, other: &Self) -> bool {
        other.0.iter().all(|[start, end]| {
            let i = self.0.partition_point(|range| range[1] < *start);
            self.0.get(i).is_some_and(|[a, b]| a <= start && end <= b)
        })
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// The messages from one read. The transaction that registers reads assigns their order,
/// distinguishing even reads in the same millisecond.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Coverage {
    pub sent: Groups,
    pub unsent: Groups,
    /// After a failure, use these groups to check whether the original range is now fully covered.
    /// Successful reviews can discard them.
    pub requested: Groups,
    last_active: Option<i64>,
    /// The timestamp of the latest message sent for review. Older records lack this timestamp, so
    /// those reviews cannot tell us what happened after a change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_sent: Option<i64>,
    order: u64,
    pub generation: u64,
    inputs: u64,
    fingerprint: u64,
}

/// Project reviews and reviews for This Mac share results when they use the same settings.
fn same_setup(a: &ReviewPlace, b: &ReviewPlace) -> bool {
    a.tool == b.tool && a.setup == b.setup
}

/// Stores a single fingerprint for the message prefix. On the next review, compare fingerprints at
/// the previous endpoint so newly appended messages do not affect the comparison.
pub(crate) fn snapshot(
    book: &Book,
    request: &Request,
    window: Option<ReviewWindow>,
) -> BTreeMap<String, Coverage> {
    let mut latest = BTreeMap::<&str, &Coverage>::new();
    for row in book
        .runs
        .values()
        .filter(|row| same_setup(&row.run.place, &request.place))
    {
        for (id, c) in &row.coverage {
            let old = latest.entry(id).or_insert(c);
            if old.order < c.order {
                *old = c;
            }
        }
    }
    let mut result = BTreeMap::new();
    for (row, session) in &request.sessions {
        let old = latest.get(row.id.as_str());
        let order = old.map_or(1, |c| c.order.saturating_add(1));
        let mut generation = order;
        let mut hash = DefaultHasher::new();
        let mut inputs = 0;
        let mut unsent = Groups::default();
        let mut requested = Groups::default();
        for (number, time, identity) in session.review_inputs() {
            (number, identity).hash(&mut hash);
            inputs += 1;
            if let Some(prior) = old
                && prior.inputs == inputs
                && prior.fingerprint == hash.finish()
            {
                generation = prior.generation;
            }
            unsent.push(number);
            if window.is_none_or(|interval| interval.contains(time)) {
                requested.push(number);
            }
        }
        result.insert(
            row.id.clone(),
            Coverage {
                order,
                generation,
                inputs,
                fingerprint: hash.finish(),
                last_active: session.summary().last_active,
                last_sent: None,
                sent: Groups::default(),
                unsent,
                requested,
            },
        );
    }
    result
}

/// Review material is chronological, so group numbers may be out of order. Move only quotes present
/// in the final material into the sent set.
pub(crate) fn record(coverage: &mut BTreeMap<String, Coverage>, quotes: &[Quote]) {
    let mut by_session = BTreeMap::<&str, (Vec<u32>, Option<i64>)>::new();
    for quote in quotes {
        let (turns, last) = by_session.entry(&quote.session.id).or_default();
        turns.push(quote.turn);
        *last = (*last).max(quote.time);
    }
    for (id, c) in coverage {
        let (mut sent, last) = by_session.remove(id.as_str()).unwrap_or_default();
        c.last_sent = last;
        sent.sort_unstable();
        let mut sent = sent.into_iter().peekable();
        let all = std::mem::take(&mut c.unsent);
        for [start, end] in all.0 {
            for n in start..=end {
                if sent.next_if_eq(&n).is_some() {
                    c.sent.push(n);
                } else {
                    c.unsent.push(n);
                }
            }
        }
    }
}

/// Returns successful reviews for the same settings across This Mac and all project scopes.
pub(crate) fn succeeded<'a>(
    book: &'a Book,
    place: &ReviewPlace,
) -> impl Iterator<Item = &'a History> {
    book.runs
        .values()
        .map(AsRef::as_ref)
        .filter(move |h| same_setup(&h.run.place, place) && h.run.state.succeeded())
}

/// Returns the latest read and the messages sent in successful reviews of the same session version.
/// Failed attempts add no coverage.
pub(crate) fn totals<'a>(
    book: &'a Book,
    place: &ReviewPlace,
) -> BTreeMap<&'a str, (&'a Coverage, Groups)> {
    let mut result = BTreeMap::new();
    for history in book
        .runs
        .values()
        .filter(|h| same_setup(&h.run.place, place))
    {
        for (id, c) in &history.coverage {
            let (latest, all) = result.entry(id.as_str()).or_insert((c, Groups::default()));
            if latest.order < c.order {
                if latest.generation != c.generation {
                    *all = Groups::default();
                }
                *latest = c;
            }
            if latest.generation == c.generation && history.run.state.succeeded() {
                all.0.extend_from_slice(&c.sent.0);
            }
        }
    }
    for (_, all) in result.values_mut() {
        all.normalize();
    }
    result
}

/// Returns a timestamp only if successful reviews cover every gap in the latest snapshot.
pub(crate) fn reviewed(book: &Book, place: &ReviewPlace) -> Vec<ReviewedSpan> {
    totals(book, place)
        .into_iter()
        .filter(|(_, (_, all))| !all.is_empty())
        .map(|(id, (latest, all))| ReviewedSpan {
            session: id.to_owned(),
            through: latest
                .last_active
                .filter(|_| all.covers(&latest.unsent) && all.covers(&latest.sent)),
        })
        .collect()
}
