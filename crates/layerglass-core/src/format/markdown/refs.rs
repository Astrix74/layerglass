//! Finds paths in Markdown `@` imports and links outside code. The full file view marks them as
//! clickable references. The CLAUDE.md reader follows imports to locate the imported files. For
//! import syntax, see "Import additional files" at <https://code.claude.com/docs/en/memory>.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use super::{body_start, fence_line};

/// The kind of reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RefKind {
    /// An `@path` import, read along with the file that imports it.
    Import,
    /// A Markdown link `[text](path)`, read only when needed.
    Link,
}

/// A path mentioned in the file. `start..end` is its byte range within the line identified by
/// `line`.
#[derive(Debug, Clone)]
pub(crate) struct Ref {
    /// The line number, counting from 0.
    pub line: usize,
    /// The starting byte offset within the line, at `@` for an import or `[` for a link.
    pub start: usize,
    /// The exclusive end byte offset within the line.
    pub end: usize,
    pub kind: RefKind,
    /// The path with `@` and trailing punctuation removed for imports. For links, strips `#…` and
    /// `?…` and converts `%20` back to spaces.
    pub target: String,
}

/// Returns `@` imports and local Markdown links in source order. Skips front matter, fenced and
/// inline code, and whole lines from a leading `<!--` through the line containing `-->`.
pub(crate) fn refs(text: &str) -> Vec<Ref> {
    let skip = body_start(text);
    let mut fence = None;
    let mut out = Vec::new();
    // Track whether we're inside a multiline HTML comment.
    let mut comment = false;
    for (n, line) in text.split('\n').enumerate().skip(skip) {
        if fence_line(line, &mut fence) || fence.is_some() {
            continue;
        }
        // Block HTML comments are stripped before Claude reads the file
        // (https://code.claude.com/docs/en/memory), so paths in them aren't imported.
        if comment || line.trim_start().starts_with("<!--") {
            let opened_here = !comment;
            // If the comment starts on this line, look for its end after `<!--`. If we're already
            // in a comment, search the whole line.
            let rest = if opened_here {
                &line[line.find("<!--").map_or(0, |i| i + 4)..]
            } else {
                line
            };
            // Without a `-->` on this line, the comment continues onto the next.
            comment = !rest.contains("-->");
            continue;
        }
        let spans = code_spans(line);
        imports(line, n, &spans, &mut out);
        links(line, n, &spans, &mut out);
    }
    out.sort_by_key(|r| (r.line, r.start));
    out
}

/// Returns byte ranges of inline code on a line. Each span runs from a sequence of backticks
/// through the next run of the same length. Under CommonMark, an unmatched run is plain text. Finds
/// all runs, then records the next run of equal length for each. Two passes keep the scan fast even
/// on long lines with many runs of varying lengths.
pub(crate) fn code_spans(line: &str) -> Vec<Range<usize>> {
    // Scan bytes directly. An ASCII backtick can't occur inside a Chinese character.
    let b = line.as_bytes();
    // Record the start and length of each run of backticks.
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'`' {
            i += 1;
            continue;
        }
        let start = i;
        while i < b.len() && b[i] == b'`' {
            i += 1;
        }
        runs.push((start, i - start));
    }
    // Find the index of the next run of equal length for each run. Walk backward, remembering the
    // nearest run of each length.
    let mut next_same: Vec<Option<usize>> = vec![None; runs.len()];
    let mut last_seen: HashMap<usize, usize> = HashMap::new();
    for k in (0..runs.len()).rev() {
        next_same[k] = last_seen.get(&runs[k].1).copied();
        last_seen.insert(runs[k].1, k);
    }
    // Pair runs from left to right. Intervening runs of other lengths are code. Resume with the run
    // after the closing one.
    let mut out = Vec::new();
    let mut k = 0;
    while k < runs.len() {
        match next_same[k] {
            Some(close) => {
                let (close_start, close_len) = runs[close];
                out.push(runs[k].0..close_start + close_len);
                k = close + 1;
            }
            None => k += 1,
        }
    }
    out
}

/// Checks whether byte offset `at` falls inside an inline code span.
fn inside(spans: &[Range<usize>], at: usize) -> bool {
    spans.iter().any(|r| r.contains(&at))
}

/// English and Chinese sentence punctuation immediately following a path. We assume it falls
/// outside the path because the documentation specifies the first unescaped space as a terminator
/// but says nothing about punctuation.
const TRAILING: &[char] = &[
    '.', ',', ';', ':', '!', '?', ')', ']', '}', '"', '\'', '。', '，', '；', '：', '）', '、',
];

/// Appends `@` imports from line `n` to `out`. `spans` marks inline code. As documented, quoted
/// paths are ignored and `\ ` represents a space. This reader stops at other whitespace and assumes
/// trailing sentence punctuation is outside the path (see `TRAILING`).
fn imports(line: &str, n: usize, spans: &[Range<usize>], out: &mut Vec<Ref>) {
    for (at, _) in line.match_indices('@') {
        // Only an `@` at the start of a line or after whitespace starts an import. Ignore
        // occurrences in email addresses and inline code.
        if inside(spans, at)
            || line[..at]
                .chars()
                .next_back()
                .is_some_and(|c| !c.is_whitespace())
        {
            continue;
        }
        let rest = &line[at + 1..];
        // The official documentation excludes quoted paths from imports.
        if rest.is_empty() || rest.starts_with(['"', '\'']) {
            continue;
        }
        // Stop at whitespace except for a backslash followed by a space. Collect the decoded path
        // in `path` and track its byte length in `rest` with `len`.
        let mut path = String::new();
        let mut len = 0;
        let mut chars = rest.char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            // A `\ ` represents one space in the path but takes two bytes in the source.
            if c == '\\' && rest[i + 1..].starts_with(' ') {
                path.push(' ');
                chars.next();
                len = i + 2;
                continue;
            }
            if c.is_whitespace() {
                break;
            }
            path.push(c);
            len = i + c.len_utf8();
        }
        // Strip trailing punctuation and discard the path if nothing remains.
        let kept = path.trim_end_matches(TRAILING);
        if kept.is_empty() {
            continue;
        }
        out.push(Ref {
            line: n,
            start: at,
            // Add one byte for `@` and the path's byte length, then subtract the stripped
            // punctuation.
            end: at + 1 + len - (path.len() - kept.len()),
            kind: RefKind::Import,
            target: kept.to_owned(),
        });
    }
}

/// Matches a Markdown link `[text](target)`. Group 1 captures the optional leading `!` that marks
/// an image, group 2 the text in brackets, and group 3 the target. The target can be enclosed in
/// angle brackets and followed by a quoted title. Whitespace is allowed at either end inside the
/// parentheses.
pub(crate) static LINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(!?)\[([^\]\n]*)\]\(\s*<?([^)\s>]+)>?(?:\s+(?:"[^"]*"|'[^']*'))?\s*\)"#)
        .expect("valid pattern")
});

/// A scheme at the start of an address, such as `https:` or `mailto:`. It starts with a letter,
/// allows letters, digits, `+`, `.`, and `-` after it, and ends with a colon.
static SCHEME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z][A-Za-z0-9+.-]*:").expect("valid pattern"));

/// Finds Markdown links to local files on this line and appends them to `out`. `n` is the line
/// number and `spans` marks inline code on that line. Skips images, URLs, and links within the page
/// (`#…`). Strips `#…` and `?…` from targets and converts `%20` back to spaces.
fn links(line: &str, n: usize, spans: &[Range<usize>], out: &mut Vec<Ref>) {
    for caps in LINK.captures_iter(line) {
        // Group 0 covers the entire link.
        let Some(whole) = caps.get(0) else { continue };
        // Skip images and links in inline code.
        if inside(spans, whole.start()) || &caps[1] == "!" {
            continue;
        }
        let target = &caps[3];
        // URLs and links within the page don't refer to files on this Mac.
        if SCHEME.is_match(target) || target.starts_with('#') {
            continue;
        }
        // Strip `#heading` and `?query` and convert `%20` back to spaces.
        let path = target
            .split(['#', '?'])
            .next()
            .unwrap_or_default()
            .replace("%20", " ");
        if path.is_empty() {
            continue;
        }
        out.push(Ref {
            line: n,
            start: whole.start(),
            end: whole.end(),
            kind: RefKind::Link,
            target: path,
        });
    }
}

/// The maximum extension length in bytes for `@name.extension` imports without a `/`, such as those
/// ending in `.md`, `.json`, or `.toml`.
const MAX_EXTENSION: usize = 5;

/// After a failed lookup, checks whether the text alone warrants a missing file diagnostic. `@team`
/// could be a mention and `@playwright/test` an npm package. Explicit relative paths such as
/// `@./playwright/test` and filenames such as `@docs/notes.md` can still be reported as missing.
/// References that resolve to local files bypass this heuristic.
pub(crate) fn looks_like_path(target: &str) -> bool {
    if let Some((scope, package)) = target.split_once('/') {
        let package_part = |part: &str| {
            !part.is_empty()
                && part.as_bytes()[0].is_ascii_alphanumeric()
                && part.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_')
                })
        };
        if package_part(scope) && package_part(package) {
            return false;
        }
    }
    target.starts_with('~')
        || target.contains('/')
        || target
            .rsplit_once('.')
            .is_some_and(|(stem, ext)| !stem.is_empty() && (1..=MAX_EXTENSION).contains(&ext.len()))
}
