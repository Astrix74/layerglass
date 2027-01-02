//! ZCode uses its own front matter syntax instead of standard YAML. Skills and commands recognize
//! only unindented key-value pairs such as `key: value`. Subagents have separate rules. Layerglass
//! reads one line at a time to match ZCode because YAML can reject unquoted descriptions containing
//! a colon followed by a space.
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/skills/index.ts>
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/shared/src/subagent-profile-frontmatter.ts>

const FENCE: &str = "---";

/// The start of a Markdown file.
pub(super) enum Front<'a> {
    /// The entire file is body text. Empty front matter also counts as absent.
    Missing {
        body: &'a str,
    },
    Present {
        header: Header<'a>,
        body: &'a str,
    },
    /// No closing delimiter was found within the read limit. More content remains, so the result is
    /// uncertain.
    Unfinished,
}

/// Front matter lines numbered from 1.
pub(super) struct Header<'a> {
    /// Line numbers and contents with indentation preserved.
    lines: Vec<(u32, &'a str)>,
}

/// Splits the opening text into front matter and body. `more` indicates that some content remains
/// unread.
pub(super) fn split(text: &str, more: bool) -> Front<'_> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut rows = text.split_inclusive('\n');
    if !text.starts_with(FENCE) || rows.next().is_none_or(|line| line.trim() != FENCE) {
        return Front::Missing { body: text };
    }
    let mut lines = Vec::new();
    let mut read = text.find('\n').map_or(text.len(), |at| at + 1);
    for (n, row) in rows.enumerate() {
        read += row.len();
        if row.trim() == FENCE {
            // ZCode treats an empty block between delimiters as absent front matter.
            if lines.iter().all(|(_, line): &(u32, &str)| line.is_empty()) && lines.len() < 2 {
                return Front::Missing {
                    body: &text[read..],
                };
            }
            return Front::Present {
                header: Header { lines },
                body: &text[read..],
            };
        }
        lines.push((n as u32 + 2, row.trim_end_matches(['\n', '\r'])));
    }
    if more {
        Front::Unfinished
    } else {
        Front::Missing { body: text }
    }
}

/// Removes one pair of matching quotes around the value.
fn unquote(value: &str) -> &str {
    ['"', '\'']
        .iter()
        .find_map(|&quote| value.strip_prefix(quote)?.strip_suffix(quote))
        .unwrap_or(value)
}

/// Strips a trailing comment from a value. A quoted `#` doesn't start a comment.
fn uncommented(value: &str) -> &str {
    let mut quote = None;
    let mut previous = '\0';
    for (at, c) in value.char_indices() {
        if matches!(c, '"' | '\'') && previous != '\\' {
            quote = match quote {
                Some(open) if open == c => None,
                None => Some(c),
                open => open,
            };
        }
        if quote.is_none() && c == '#' && previous.is_whitespace() {
            return value[..at].trim_end();
        }
        previous = c;
    }
    value
}

/// `mcpServers` accepts only server names. Mappings such as `{…}` or `name: …` aren't allowed.
fn server_name(item: &str) -> bool {
    let item = uncommented(item.trim());
    let text = unquote(item);
    if text != item {
        return !text.trim().is_empty();
    }
    let word = item.to_ascii_lowercase();
    let number = item.parse::<f64>().is_ok() && item.contains(|c: char| c.is_ascii_digit());
    let list = item.starts_with('[') && item.ends_with(']');
    let mapping = item.starts_with('{') && item.ends_with('}')
        || item
            .split_once(':')
            .is_some_and(|(_, rest)| rest.is_empty() || rest.starts_with(char::is_whitespace));
    !item.is_empty()
        && !number
        && !list
        && !mapping
        && !matches!(word.as_str(), "null" | "~" | "true" | "false")
}

impl Header<'_> {
    /// Returns a skill or command field and its line number. Uses the last field with that name and
    /// ignores indented lines. A missing value returns nothing, while empty quotes yield an empty
    /// string. ZCode treats these cases differently. Only skills support `blocks`, which allows
    /// multiline text introduced by `>` or `|`.
    pub(super) fn field(&self, key: &str, blocks: bool) -> Option<(String, u32)> {
        let mut found = None;
        for (n, (line, row)) in self.lines.iter().enumerate() {
            if row.starts_with(char::is_whitespace) || row.starts_with('#') {
                continue;
            }
            let Some((name, value)) = row.split_once(':') else {
                continue;
            };
            if name.trim() != key {
                continue;
            }
            let value = value.trim();
            let value = if blocks && matches!(value, ">" | ">+" | ">-" | "|" | "|+" | "|-") {
                self.block(n + 1)
            } else {
                value.to_owned()
            };
            found = (!value.is_empty()).then(|| (unquote(&value).trim().to_owned(), *line));
        }
        found
    }

    /// Starting at `start`, joins consecutive indented or blank lines with spaces to form one
    /// paragraph.
    fn block(&self, start: usize) -> String {
        self.lines[start..]
            .iter()
            .take_while(|(_, row)| row.trim().is_empty() || row.starts_with(char::is_whitespace))
            .map(|(_, row)| row.trim())
            .filter(|row| !row.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// An unindented subagent field's line number, value without comments, and position in the
    /// front matter.
    fn profile_field(&self, key: &str) -> Option<(u32, &str, usize)> {
        self.lines
            .iter()
            .enumerate()
            .rev()
            .find_map(|(n, (line, row))| {
                let (name, value) = row.split_once(':')?;
                // The field name must start in the first column. Spaces before the colon are
                // allowed.
                (name.trim_end() == key).then(|| (*line, uncommented(value.trim()), n))
            })
    }

    /// A subagent string field. Numbers, booleans, lists, and null don't count as strings.
    pub(super) fn profile_text(&self, key: &str) -> Option<(String, u32)> {
        let (line, value, _) = self.profile_field(key)?;
        let list = value.starts_with('[') && value.ends_with(']');
        let object = value.starts_with('{')
            && value.ends_with('}')
            && serde_json::from_str::<serde_json::Value>(value).is_ok();
        let number = !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit());
        if list || object || number || matches!(value, "" | "true" | "false") {
            return None;
        }
        let text = unquote(value).trim();
        (!text.is_empty()).then(|| (text.to_owned(), line))
    }

    /// Checks the subagent's `mcpServers` syntax. ZCode discards the entire file if it's invalid.
    /// An absent field is valid.
    pub(super) fn profile_servers_valid(&self) -> bool {
        let Some((_, value, at)) = self.profile_field("mcpServers") else {
            return true;
        };
        if let Some(list) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
            // A trailing comma doesn't count as an item.
            let list = list.trim_end();
            let list = list.strip_suffix(',').unwrap_or(list);
            return list.trim().is_empty() || list.split(',').all(server_name);
        }
        if !value.is_empty() {
            return false;
        }
        // If the value isn't on the same line, the following lines must list names in the form `-
        // name`.
        let mut items = 0;
        for (_, row) in &self.lines[at + 1..] {
            let row = row.trim_end();
            if row.trim().is_empty() || row.trim_start().starts_with('#') {
                continue;
            }
            match row.trim_start().strip_prefix("- ") {
                Some(item) if server_name(item) => items += 1,
                Some(_) => return false,
                None if row.starts_with(char::is_whitespace) => return false,
                None => break,
            }
        }
        items > 0
    }
}

/// Finds a fallback description in the body by taking the first line with text after stripping
/// heading and list markers.
pub(super) fn first_text(body: &str) -> Option<&str> {
    body.lines().find_map(|line| {
        // Strip spaces after heading markers only when the markers start in the first column,
        // matching ZCode's replacement order.
        let line = match line.trim_start_matches('#') {
            rest if rest.len() < line.len() => rest.trim_start(),
            _ => line,
        };
        let text = line.strip_prefix(['-', '*']).unwrap_or(line).trim();
        (!text.is_empty()).then_some(text)
    })
}
