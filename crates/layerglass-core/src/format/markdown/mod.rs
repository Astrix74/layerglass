//! Reads front matter, the first heading, and paths (`@` imports and links) in Markdown instruction
//! files. Skips inline code and fenced code blocks, as Claude Code does. See "Import additional
//! files" at <https://code.claude.com/docs/en/memory>. Lines are separated by `\n` and numbered
//! from 0. Readers, `reading/frontmatter.rs`, and `Scan::read_file` use these functions.

/// Parses front matter as full YAML and defines how to read field values.
mod front_matter;
/// Paths in the file from `@` imports and Markdown links.
mod refs;
#[cfg(test)]
#[path = "../../../tests/unit/format/markdown.rs"]
mod tests;

use std::sync::LazyLock;

use regex::Regex;

// Re-export the front matter and reference types and functions here. Syntax highlighting uses the
// same rules for inline code and links as the reference reader.
pub(crate) use front_matter::{header_range, invocation, is_true, parse, split_list};
pub(crate) use refs::{LINK, Ref, RefKind, code_spans, looks_like_path, refs};

/// Returns the zero-based line after the closing `---` or `...`, or 0 without front matter.
fn body_start(text: &str) -> usize {
    header_range(text).map_or(0, |range| {
        text[..range.end]
            .bytes()
            .filter(|byte| *byte == b'\n')
            .count()
            + 1
    })
}

/// Returns the first nonblank line of the body with surrounding whitespace removed.
pub(crate) fn first_line(text: &str) -> Option<&str> {
    text.split('\n')
        .skip(body_start(text))
        .map(str::trim)
        .find(|line| !line.is_empty())
}

/// CommonMark requires a fence of at least three consecutive backticks or `~` characters.
const MIN_FENCE: usize = 3;

/// CommonMark allows a closing fence up to three spaces of indentation beyond its containing block.
/// A more deeply indented line is part of the code.
const MAX_CLOSE_INDENT: usize = 3;

/// The number of spaces a tab counts toward indentation.
const TAB_WIDTH: usize = 4;

/// An open fence, recording the character, run length, and indentation of its opening line.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Fence {
    /// A backtick or `~`.
    mark: char,
    /// The length of the opening run.
    run: usize,
    /// The indentation of the opening line in columns.
    indent: usize,
}

/// A fenced code block starts with three or more backticks or `~` characters and ends with at least
/// as many of the same character. Returns `true` if this line is itself a fence and updates `open`
/// to track the current fence. Callers check each line once. If `open` isn't `None` afterward, the
/// line is in a code block.
pub(crate) fn fence_line(line: &str, open: &mut Option<Fence>) -> bool {
    let rest = line.trim_start_matches([' ', '\t']);
    // Count one column per space and four per tab.
    let indent: usize = line[..line.len() - rest.len()]
        .chars()
        .map(|c| if c == '\t' { TAB_WIDTH } else { 1 })
        .sum();
    let Some(mark) = rest.chars().next().filter(|c| matches!(c, '`' | '~')) else {
        return false;
    };
    // Count consecutive occurrences of the same character at the start.
    let run = rest.chars().take_while(|&x| x == mark).count();
    if run < MIN_FENCE {
        return false;
    }
    match *open {
        // With no fence open, accept an opening fence at any indentation. In CommonMark, four or
        // more spaces at the top level start an indented code block, while fences in list items
        // follow the item's content indentation. In both cases the lines are code, so `@path`
        // inside them isn't an import. We assume Claude Code handles this the same way because its
        // parsing rules here are undocumented.
        None => {
            *open = Some(Fence { mark, run, indent });
            true
        }
        // A closing fence uses the same character at least as many times, has only whitespace after
        // it, and is indented at most three columns beyond the opening fence. A more deeply
        // indented fence is part of the code, as in documentation showing how to write a code
        // block. Both fence characters take one byte each, so the character count `run` also serves
        // as a byte offset for slicing.
        Some(fence)
            if mark == fence.mark
                && run >= fence.run
                && indent <= fence.indent + MAX_CLOSE_INDENT
                && rest[run..].trim().is_empty() =>
        {
            *open = None;
            true
        }
        // A line that looks like a fence but can't close the block is just text inside it.
        Some(_) => false,
    }
}

/// An ATX heading starts with up to three spaces of indentation, 1 to 6 `#` characters, and at
/// least one space or tab before the heading text. An optional closing run of `#` characters
/// preceded by a space is decorative. The capture group uses a lazy `.*?` to capture just the
/// heading text, leaving trailing `#` characters and spaces to the rest of the pattern.
pub(crate) static HEADING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^ {0,3}#{1,6}[ \t]+(.*?)(?:[ \t]+#+)?[ \t]*$").expect("valid pattern")
});

/// Returns the file's first heading as a hint in the list. Skips front matter, fenced code blocks,
/// and empty headings.
pub(crate) fn first_heading(text: &str) -> Option<String> {
    let mut fence = None;
    for line in text.split('\n').skip(body_start(text)) {
        // Skip both the fences and the lines inside the code block.
        if fence_line(line, &mut fence) || fence.is_some() {
            continue;
        }
        if let Some(caps) = HEADING.captures(line) {
            let heading = caps[1].trim();
            if !heading.is_empty() {
                return Some(heading.to_owned());
            }
        }
    }
    None
}
