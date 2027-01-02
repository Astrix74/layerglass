//! Regular expressions for masking. They use the same syntax as `regex` and expose only the
//! searches masking needs.
//!
//! A regex search needs a mutable cache. By default, `regex` distributes requests across several
//! stacks in each pattern's cache pool. The number of stacks scales with available parallelism. We
//! have many patterns with large caches, and the app often switches background threads. Searching
//! and opening files a few times can retain tens of extra megabytes. We use `regex-automata`
//! directly to share one stack per pattern.

use std::ops::Range;

use regex_automata::meta::{Config, Regex};
use regex_automata::nfa::thompson::WhichCaptures;
use regex_automata::util::captures;
use regex_automata::{Input, MatchKind, PatternID, PatternSet};

/// The cache limit per pattern. Matches the `regex` default.
const PATTERN_CACHE: usize = 2 * 1024 * 1024;
/// The size limit for a compiled pattern. Matches the `regex` default.
const PROGRAM_SIZE: usize = 10 * 1024 * 1024;

/// Settings shared by both pattern types. The first thread to use a pattern gets a dedicated cache.
/// Other threads share one pool that grows to meet peak concurrent demand.
fn config(cache: usize) -> Config {
    Regex::config()
        .nfa_size_limit(Some(PROGRAM_SIZE))
        .hybrid_cache_capacity(cache)
        .pool_capacity(1)
}

/// A pattern hardcoded in the source.
pub(super) struct Pattern(Regex);

impl Pattern {
    /// Compiles a pattern. The pattern is fixed, so compilation can fail only because of a coding
    /// error. That's why we use `expect`, which docs/code-style.md allows only in tests and for
    /// hardcoded regular expressions.
    pub(super) fn new(source: &str) -> Self {
        Self(
            Regex::builder()
                .configure(config(PATTERN_CACHE))
                .build(source)
                .expect("secret patterns are valid"),
        )
    }

    /// Returns whether the pattern matches anywhere in `text`.
    pub(super) fn is_match(&self, text: &str) -> bool {
        self.0.is_match(text)
    }

    /// Returns the range of the first match.
    pub(super) fn find(&self, text: &str) -> Option<Range<usize>> {
        self.0.find(text).map(|found| found.range())
    }

    /// Returns the range of each match.
    pub(super) fn find_iter(&self, text: &str) -> impl Iterator<Item = Range<usize>> {
        self.0.find_iter(text).map(|found| found.range())
    }

    /// Returns the first match that starts at byte `at` or later, with its capture groups.
    pub(super) fn captures_at<'t>(&self, text: &'t str, at: usize) -> Option<Captures<'t>> {
        let mut groups = self.0.create_captures();
        let rest = Input::new(text).range(at..);
        self.0.search_captures(&rest, &mut groups);
        groups.is_match().then_some(Captures { text, groups })
    }

    /// Returns each match with its capture groups.
    pub(super) fn captures_iter<'t>(&self, text: &'t str) -> impl Iterator<Item = Captures<'t>> {
        self.0
            .captures_iter(text)
            .map(move |groups| Captures { text, groups })
    }
}

/// A single match with capture groups accessible by name.
pub(super) struct Captures<'t> {
    text: &'t str,
    groups: captures::Captures,
}

impl<'t> Captures<'t> {
    /// Returns the entire match.
    pub(super) fn whole(&self) -> Option<Group<'t>> {
        self.group(self.groups.get_group(0))
    }

    /// Returns the group called `name`, or `None` if it didn't participate in this match.
    pub(super) fn name(&self, name: &str) -> Option<Group<'t>> {
        self.group(self.groups.get_group_by_name(name))
    }

    /// Pairs the group's range with its text.
    fn group(&self, span: Option<regex_automata::Span>) -> Option<Group<'t>> {
        let range = span?.range();
        Some(Group {
            text: &self.text[range.clone()],
            range,
        })
    }
}

/// The text a group captures and its range in the original text.
pub(super) struct Group<'t> {
    pub(super) text: &'t str,
    pub(super) range: Range<usize>,
}

/// A set of patterns that a single scan can check for matches.
pub(super) struct Patterns(Regex);

impl Patterns {
    /// Compiles a set of patterns with a cache limit of `cache`. `MatchKind::All` counts every
    /// pattern that matches, even when matches overlap. Missing one could leave a secret exposed.
    /// We only need to know which patterns match, so we skip tracking capture group positions. This
    /// cuts each cache to a tenth of its size.
    pub(super) fn new<S: AsRef<str>>(sources: &[S], cache: usize) -> Self {
        Self(
            Regex::builder()
                .configure(
                    config(cache)
                        .match_kind(MatchKind::All)
                        .which_captures(WhichCaptures::None),
                )
                .build_many(sources)
                .expect("secret patterns are valid"),
        )
    }

    /// Returns the patterns that matched in `text`.
    pub(super) fn present(&self, text: &str) -> Present {
        let mut found = PatternSet::new(self.0.pattern_len());
        self.0.which_overlapping_matches(&text.into(), &mut found);
        Present(found)
    }
}

/// The subset of patterns that matched.
pub(super) struct Present(PatternSet);

impl Present {
    /// Returns whether any pattern matched.
    pub(super) fn any(&self) -> bool {
        !self.0.is_empty()
    }

    /// Returns whether the pattern at index `at` matched.
    pub(super) fn has(&self, at: usize) -> bool {
        PatternID::new(at).is_ok_and(|id| self.0.contains(id))
    }
}
