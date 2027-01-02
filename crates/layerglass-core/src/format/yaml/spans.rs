//! Adds source byte ranges to YAML parser events. yaml-rust2 markers give the start positions.
//! Adjacent tokens and the source text supply the end positions. The library handles decoding and
//! syntax. This module only identifies string boundaries, using the Scanner and Token APIs in
//! yaml-rust2 0.13.

use std::collections::BTreeMap;
use std::ops::Range;

use yaml_rust2::scanner::{Scanner, TScalarStyle, TokenType};

use crate::format::json::Error;
use crate::model::ParseErrorCode;

/// Token positions. Empty values have no scalar token, so the colon or sequence dash that
/// introduces them supplies their position.
pub(super) struct Spans {
    /// The full range and string content range of each scalar or alias.
    values: BTreeMap<usize, (Range<usize>, Range<usize>)>,
    /// Colons after object keys in source order.
    mapping: Vec<usize>,
    /// Library markers and dash positions for block sequence items in source order. Each marker is
    /// already past the dash and inline whitespace.
    sequence: Vec<(usize, usize)>,
}

impl Spans {
    /// Returns the recorded source ranges for a scalar.
    pub(super) fn get(&self, at: &usize) -> Option<&(Range<usize>, Range<usize>)> {
        self.values.get(at)
    }

    /// Locates the declaration of an empty value. `after` is the end of the preceding item or key
    /// and `before` is the parser's next marker.
    pub(super) fn empty_at(
        &self,
        after: usize,
        before: usize,
        sequence: bool,
    ) -> Option<Range<usize>> {
        let at = if sequence {
            // The next item's marker can also be the event position of the current empty value, so
            // exclude that item.
            let end = self.sequence.partition_point(|(at, _)| *at < before);
            self.sequence[..end]
                .last()
                .map(|(_, at)| *at)
                .filter(|at| *at >= after)
                // If the file has no final newline, the current item's own marker can also coincide
                // with the end event.
                .or_else(|| {
                    self.sequence
                        .get(end)
                        .filter(|(at, _)| *at == before)
                        .map(|(_, at)| *at)
                })
        } else {
            // In a flow mapping, an empty value event can point directly to its own colon.
            let end = self.mapping.partition_point(|at| *at <= before);
            self.mapping[..end].last().copied()
        };
        at.filter(|at| *at >= after).map(|at| at..at + 1)
    }
}

/// Scans YAML to locate each scalar's range. `offset` is where the YAML starts in the full Markdown
/// text. Errors retain only a safe position and reason code. The library's English error messages
/// stay out of reports.
pub(super) fn scan(
    text: &str,
    offset: usize,
    positions: &super::positions::Positions,
) -> Result<Spans, Error> {
    let mut scanner = Scanner::new(text.chars());
    let mut tokens = Vec::new();
    while let Some(token) = scanner.next_token().map_err(|error| Error {
        at: offset + positions.byte(*error.marker()),
        code: ParseErrorCode::YamlSyntax,
    })? {
        tokens.push(token);
    }
    let starts: Vec<usize> = tokens
        .iter()
        .map(|token| {
            let at = positions.byte(token.0);
            if matches!(token.1, TokenType::BlockEntry) {
                block_entry_at(text, at)
            } else {
                at
            }
        })
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut spans = Spans {
        values: BTreeMap::new(),
        mapping: Vec::new(),
        sequence: Vec::new(),
    };
    for token in tokens {
        let at = offset + positions.byte(token.0);
        match &token.1 {
            TokenType::Value => spans.mapping.push(at),
            TokenType::BlockEntry => spans
                .sequence
                .push((at, offset + block_entry_at(text, at - offset))),
            _ => {}
        }
        if let TokenType::Alias(name) = &token.1 {
            let start = offset + positions.byte(token.0);
            let range = start..start + 1 + name.len();
            spans.values.insert(start, (range.clone(), range));
            continue;
        }
        let TokenType::Scalar(style, decoded) = token.1 else {
            continue;
        };
        let start = positions.byte(token.0);
        let next = starts.partition_point(|at| *at <= start);
        let limit = starts.get(next).copied().unwrap_or(text.len());
        let (whole, content) = scalar(text, start, limit, style, token.0.col(), &decoded);
        spans.values.insert(
            offset + start,
            (
                offset + whole.start..offset + whole.end,
                offset + content.start..offset + content.end,
            ),
        );
    }
    Ok(spans)
}

/// Locates the dash of a block sequence item. In yaml-rust2, `fetch_block_entry` consumes the dash,
/// inline whitespace, and comments before emitting the marker.
fn block_entry_at(text: &str, at: usize) -> usize {
    let line_start = text[..at].rfind('\n').map_or(0, |at| at + 1);
    let prefix = text[line_start..at].split('#').next().unwrap_or_default();
    line_start + prefix.trim_end_matches([' ', '\t']).len().saturating_sub(1)
}

/// Finds a scalar's range. Quoted values include the quotes, block values start at the content of
/// the first line, and plain values exclude comments and trailing whitespace.
fn scalar(
    text: &str,
    start: usize,
    limit: usize,
    style: TScalarStyle,
    indent: usize,
    decoded: &str,
) -> (Range<usize>, Range<usize>) {
    match style {
        TScalarStyle::SingleQuoted | TScalarStyle::DoubleQuoted => {
            let end = quoted_end(text, start, limit, style == TScalarStyle::SingleQuoted);
            (start..end, start + 1..end.saturating_sub(1).max(start + 1))
        }
        TScalarStyle::Literal | TScalarStyle::Folded => {
            let raw = &text[start..limit];
            // For an empty block, the marker still points to | or >. For other blocks, it already
            // points to the first character of content.
            let line_start = text[..start].rfind('\n').map_or(0, |at| at + 1);
            if raw.starts_with(['|', '>'])
                && (!text[line_start..start].trim().is_empty()
                    || decoded.trim_end_matches('\n').is_empty())
            {
                return (start..start + raw.trim_end().len(), limit..limit);
            }
            let mut end = start;
            let mut at = start;
            for (line, part) in raw.split_inclusive('\n').enumerate() {
                let body = part.trim_end_matches('\n');
                if line > 0 && !body.trim().is_empty() {
                    let spaces = body.len() - body.trim_start_matches(' ').len();
                    if spaces < indent {
                        break;
                    }
                }
                if !body.trim().is_empty() {
                    end = at + body.len();
                }
                at += part.len();
            }
            (start..end, start..end)
        }
        TScalarStyle::Plain => {
            let raw = &text[start..limit];
            let comment = raw.char_indices().find_map(|(at, c)| {
                (c == '#' && (at == 0 || raw[..at].ends_with(char::is_whitespace))).then_some(at)
            });
            let end = start + raw[..comment.unwrap_or(raw.len())].trim_end().len();
            (start..end, start..end)
        }
    }
}

/// Finds the closing quote of a string, handling backslashes in double quotes and doubled quotes in
/// single quotes.
fn quoted_end(text: &str, start: usize, limit: usize, single: bool) -> usize {
    let bytes = text.as_bytes();
    let quote = if single { b'\'' } else { b'"' };
    let mut at = start + 1;
    while at < limit {
        if !single && bytes[at] == b'\\' {
            at += 2;
        } else if bytes[at] == quote {
            if single && bytes.get(at + 1) == Some(&quote) {
                at += 2;
            } else {
                return at + 1;
            }
        } else {
            at += 1;
        }
    }
    limit
}
