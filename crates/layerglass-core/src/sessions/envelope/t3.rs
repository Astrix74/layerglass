//! Selections and file annotations that T3 Code sends to the tool. See assistantCitations.ts and
//! composerContextReferences.ts under packages/shared/src in pingdotgg/t3code at
//! f6a26a714cbd31d98535ae6866315717b5d484cb.

use super::{Envelope, Selection};
use regex::Regex;
use serde::Deserialize;
use std::collections::HashSet;
use std::sync::LazyLock;

const QUOTES: &str = "\n\n<assistant_citations>\n";
const END_QUOTES: &str = "\n</assistant_citations>";
const CONTEXT: &str = "\n\n<t3_context version=\"1\">\n";
const END_CONTEXT: &str = "\n</t3_context>";

/// Checks for an endnote block and a possible marker. `parse` verifies that the IDs match.
pub(super) fn has_envelope(text: &str) -> bool {
    let text = text.trim_end();
    (text.ends_with(END_QUOTES) && text.contains(QUOTES) && text.contains("[assistant-quote-"))
        || (text.ends_with(END_CONTEXT) && text.contains(CONTEXT) && text.contains("; ref="))
}

/// Separates the two kinds of endnotes and checks each ID against the body before removing the
/// markers. Preserves unrecognized messages for inspection.
pub(super) fn parse(text: &str) -> Option<Envelope> {
    let mut result = Envelope::default();
    let mut request = text.trim_end();
    let mut expected = HashSet::new();
    if let Some(head) = request.strip_suffix(END_CONTEXT) {
        let (body, entries) = head.rsplit_once(CONTEXT)?;
        request = body;
        for entry in entries
            .strip_suffix("\n</context>")?
            .split("\n</context>\n")
        {
            let (tag, data) = entry.split_once('\n')?;
            let (kind, id) = tag
                .strip_prefix("<context kind=\"")?
                .strip_suffix("\">")?
                .split_once("\" id=\"")?;
            let label = match kind {
                "file" | "image" => {
                    result
                        .files
                        .push(data.lines().next()?.strip_prefix("name: ")?.to_owned());
                    if kind == "file" { "File" } else { "Image" }
                }
                "review-comment" => {
                    result.notes.push(review(data)?);
                    "Review comment"
                }
                "response" => {
                    let text = data.lines().find_map(|s| s.strip_prefix("starts: "))?;
                    result.notes.push(Selection {
                        text: text.to_owned(),
                        annotation: None,
                    });
                    "Response"
                }
                _ => return None,
            };
            if !expected.insert((label, id.to_owned())) {
                return None;
            }
        }
    }
    if let Some(head) = request.strip_suffix(END_QUOTES) {
        let (body, entries) = head.rsplit_once(QUOTES)?;
        request = body;
        let (intro, data) = entries.split_once('\n')?;
        if !intro.starts_with("The following citations refer to earlier assistant responses.")
            && !intro.starts_with(
                "The following excerpts were selected from earlier assistant responses.",
            )
        {
            return None;
        }
        let entries: Vec<Quote> = serde_json::from_str(data).ok()?;
        if entries.is_empty() {
            return None;
        }
        for (index, entry) in entries.into_iter().enumerate() {
            if entry.id != format!("assistant-quote-{}", index + 1)
                || entry.citation.text.trim().is_empty()
            {
                return None;
            }
            expected.insert(("", entry.id));
            result.notes.push(Selection {
                text: entry.citation.text,
                annotation: entry.citation.comment,
            });
        }
    }
    static MARKER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\[(?:(assistant-quote-[0-9]+)|([A-Z][a-z ]+): [^;\]\n]*; ref=([A-Za-z0-9_-]{1,128}))\]").unwrap()
    });
    let mut seen = HashSet::new();
    let mut previous = 0;
    for marker in MARKER.captures_iter(request) {
        let pair = match marker.get(1) {
            Some(id) => ("", id.as_str().to_owned()),
            None => (marker.get(2)?.as_str(), marker[3].to_owned()),
        };
        if !expected.contains(&pair) {
            return None;
        }
        seen.insert(pair);
        let whole = marker.get(0)?;
        result.request.push_str(&request[previous..whole.start()]);
        previous = whole.end();
    }
    result.request.push_str(&request[previous..]);
    result.request = result.request.trim().to_owned();
    (expected == seen).then_some(result)
}

/// A quote can appear several times in the body. Each comment is kept only once.
#[derive(Deserialize)]
struct Quote {
    id: String,
    citation: Citation,
}

/// Reads only the selection and annotation. Omits the surrounding text used to locate the selection
/// and the IDs of other sessions.
#[derive(Deserialize)]
struct Citation {
    text: String,
    comment: Option<String>,
}

/// The file and line numbers help readers reconstruct the context. Only indented lines in the
/// comment block belong to the comment. Code lines appear as written.
fn review(data: &str) -> Option<Selection> {
    let mut lines = data.lines().peekable();
    let file = lines.next()?.strip_prefix("file: ")?;
    let range = lines.next()?.strip_prefix("range: ")?;
    lines.next()?.strip_prefix("section: ")?;
    let mut text = format!("{file} · {range}");
    let annotation = if lines.next_if_eq(&"comment:").is_some() {
        let mut comment = Vec::new();
        while let Some(line) = lines.next_if(|line| line.starts_with("  ")) {
            comment.push(&line[2..]);
        }
        Some(comment.join("\n"))
    } else {
        None
    };
    if let Some(language) = lines.next() {
        language.strip_suffix(':')?;
        for line in lines {
            text.push('\n');
            text.push_str(line.strip_prefix("  ")?);
        }
    }
    Some(Selection { text, annotation })
}
