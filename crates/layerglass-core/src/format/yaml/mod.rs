//! Parses YAML into a common configuration tree for Markdown front matter, field display, and
//! secret masking. yaml-rust2 handles syntax and escapes. Aliases retain the location of the
//! original anchor definition. Total expansion is limited and circular references produce a parse
//! error. See <https://docs.rs/yaml-rust2/0.13.0/>.

/// Copies anchor values within the overall limit and preserves each value's source range.
mod aliases;
/// Converts the library's line and column markers to precise UTF-8 byte offsets.
mod positions;
/// Adds the source end positions of scalars to parser events.
mod spans;
#[cfg(test)]
#[path = "../../../tests/unit/format/yaml.rs"]
mod tests;

use std::collections::HashMap;
use std::ops::Range;
use std::str::Chars;

use yaml_rust2::Yaml;
use yaml_rust2::parser::{Event, Parser, Tag};
use yaml_rust2::scanner::TScalarStyle;

use super::json::{Error, Json, Member, Node};
use crate::model::ParseErrorCode;

/// The same nesting limit as JSON, to prevent recursion from exhausting the call stack.
const MAX_DEPTH: usize = 256;

/// Parses a single YAML document. `offset` is the byte offset where the YAML starts in the full
/// display text. Rejects additional documents.
pub(crate) fn parse(text: &str, offset: usize) -> Result<Node, Error> {
    let positions = positions::Positions::new(text);
    let mut reader = Reader {
        parser: Parser::new_from_str(text),
        spans: spans::scan(text, offset, &positions)?,
        positions,
        text,
        offset,
        anchors: HashMap::new(),
        budget: aliases::Budget::new(text.len()),
        written_end: offset,
    };
    reader.next()?;
    let (event, at) = reader.next()?;
    if event == Event::StreamEnd {
        return Ok(node(at, at, Json::Object(Vec::new())));
    }
    let first = reader.next()?;
    let root = reader.value(first, 0, None)?;
    let (end, at) = reader.next()?;
    if end != Event::DocumentEnd {
        return Err(error(at));
    }
    let (end, at) = reader.next()?;
    if end != Event::StreamEnd {
        return Err(error(at));
    }
    Ok(root)
}

/// Holds the library parser, position table, and completed anchors for one parse. Registers an
/// anchor only after reading its entire value, so circular references can't expand.
struct Reader<'a> {
    parser: Parser<Chars<'a>>,
    spans: spans::Spans,
    /// Lookup table for converting markers to UTF-8 byte offsets.
    positions: positions::Positions,
    /// The YAML source, used to preserve the original spelling of complex keys.
    text: &'a str,
    /// The offset of this YAML in the displayed text.
    offset: usize,
    /// Fully parsed anchors keyed by the anchor IDs assigned by the library.
    anchors: HashMap<usize, Node>,
    /// The total copy budget shared by anchor storage and expansion.
    budget: aliases::Budget,
    /// The end of the node just read, as written at this location. For expanded aliases, `Node`
    /// separately retains the source position of the definition.
    written_end: usize,
}

impl Reader<'_> {
    /// Gets the next event and converts the library's position to an offset in the full display
    /// text.
    fn next(&mut self) -> Result<(Event, usize), Error> {
        self.parser
            .next_token()
            .map(|(event, mark)| (event, self.offset + self.positions.byte(mark)))
            .map_err(|failure| error(self.offset + self.positions.byte(*failure.marker())))
    }

    /// Reads a complete value from events and registers its anchor. `depth` is the nesting level.
    /// For an empty value, `empty_at` gives the range of the colon, dash, or key whose value was
    /// omitted.
    fn value(
        &mut self,
        first: (Event, usize),
        depth: usize,
        empty_at: Option<Range<usize>>,
    ) -> Result<Node, Error> {
        let (event, start) = first;
        if depth > MAX_DEPTH {
            return Err(Error {
                at: start,
                code: ParseErrorCode::TooDeep,
            });
        }
        let (value, anchor) = match event {
            Event::Scalar(decoded, style, anchor, tag) => {
                let (whole, content) = if decoded.is_empty() && style == TScalarStyle::Plain {
                    let whole = empty_at.unwrap_or(start..start);
                    let content = whole.start..whole.start;
                    (whole, content)
                } else {
                    self.spans
                        .get(&start)
                        .cloned()
                        .unwrap_or((start..start, start..start))
                };
                let json = scalar(decoded, style, tag.as_ref(), start)?;
                let mut value = node(whole.start, whole.end, json);
                value.string_span = matches!(value.value, Json::String(_)).then_some(content);
                (value, anchor)
            }
            Event::SequenceStart(anchor, _) => {
                let mut items = Vec::new();
                let mut last = start;
                let end = loop {
                    let next = self.next()?;
                    if next.0 == Event::SequenceEnd {
                        break self.container_end(next.1, last);
                    }
                    let empty_at = self.spans.empty_at(last, next.1, true);
                    items.push(self.value(next, depth + 1, empty_at)?);
                    last = self.written_end;
                };
                (node(start, end, Json::Array(items)), anchor)
            }
            Event::MappingStart(anchor, _) => {
                let mut members = Vec::new();
                let mut last = start;
                let end = loop {
                    let next = self.next()?;
                    if next.0 == Event::MappingEnd {
                        break self.container_end(next.1, last);
                    }
                    // An alias key takes its name from the anchor, but its source range still
                    // points to the current *anchor reference.
                    let reference = matches!(&next.0, Event::Alias(_)).then_some(next.1);
                    let key = self.value(next, depth + 1, None)?;
                    let name_at = reference.unwrap_or(key.start)..self.written_end;
                    let next = self.next()?;
                    let empty_at = self
                        .spans
                        .empty_at(name_at.end, next.1, false)
                        .or_else(|| Some(name_at.clone()));
                    let value = self.value(next, depth + 1, empty_at)?;
                    last = self.written_end;
                    members.push(Member {
                        name: self.key(&key),
                        name_at,
                        value,
                    });
                };
                let start = members
                    .iter()
                    .map(|member| member.name_at.start)
                    .min()
                    .unwrap_or(start)
                    .min(start);
                (node(start, end, Json::Object(members)), anchor)
            }
            Event::Alias(anchor) => {
                let value = self
                    .anchors
                    .get(&anchor)
                    .ok_or_else(|| alias_error(start))?;
                self.written_end = self.spans.get(&start).map_or(start, |(whole, _)| whole.end);
                return self.budget.copy(value, depth);
            }
            _ => return Err(error(start)),
        };
        self.written_end = value.end;
        if anchor != 0 {
            self.anchors.insert(anchor, self.budget.copy(&value, 0)?);
        }
        Ok(value)
    }

    /// Includes the closing delimiter for flow collections. Stops at the last member of a block
    /// collection to avoid including the next field.
    fn container_end(&self, at: usize, last: usize) -> usize {
        if self
            .text
            .as_bytes()
            .get(at.saturating_sub(self.offset))
            .is_some_and(|c| matches!(c, b']' | b'}'))
        {
            at + 1
        } else {
            last
        }
    }

    /// Uses decoded strings for configuration object keys and preserves the spelling of other YAML
    /// keys so the full field can still be viewed and located.
    fn key(&self, key: &Node) -> String {
        match &key.value {
            Json::String(text) | Json::Number(text) => text.clone(),
            Json::Bool(value) => value.to_string(),
            Json::Null => "null".to_owned(),
            _ => self
                .text
                .get(key.start - self.offset..key.end - self.offset)
                .unwrap_or("")
                .to_owned(),
        }
    }
}

/// Converts a scalar decoded by the library to a common value. Quoted and block scalars remain
/// strings. Plain scalars follow the YAML 1.2 typing rules.
fn scalar(text: String, style: TScalarStyle, tag: Option<&Tag>, at: usize) -> Result<Json, Error> {
    if style != TScalarStyle::Plain
        || tag.is_some_and(|tag| tag.handle != "tag:yaml.org,2002:" || tag.suffix == "str")
    {
        return Ok(Json::String(text));
    }
    let parsed = Yaml::from_str(&text);
    let value = match parsed {
        Yaml::Null => Json::Null,
        Yaml::Boolean(value) => Json::Bool(value),
        Yaml::Integer(_) | Yaml::Real(_) => Json::Number(text),
        _ => Json::String(text),
    };
    if let Some(tag) = tag {
        let valid = match tag.suffix.as_str() {
            "null" => matches!(value, Json::Null),
            "bool" => matches!(value, Json::Bool(_)),
            "int" | "float" => matches!(value, Json::Number(_)),
            _ => true,
        };
        if !valid {
            return Err(error(at));
        }
    }
    Ok(value)
}

/// Creates a node without a string range or structural ID. Subsequent conversion fills in the range
/// and the scan entry point supplies the ID.
fn node(start: usize, end: usize, value: Json) -> Node {
    Node {
        start,
        end,
        string_span: None,
        path_id: String::new(),
        value,
    }
}

/// Creates a YAML syntax error without source text. Its position is relative to the full display
/// text.
fn error(at: usize) -> Error {
    Error {
        at,
        code: ParseErrorCode::YamlSyntax,
    }
}

/// Marks where a reference can't be expanded within bounds so the interface can distinguish it from
/// a YAML syntax error.
fn alias_error(at: usize) -> Error {
    Error {
        at,
        code: ParseErrorCode::YamlAliasLimit,
    }
}
