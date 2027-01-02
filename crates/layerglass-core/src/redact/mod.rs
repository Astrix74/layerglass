//! Finds secret values so they can be masked before any text leaves the core. Recognizes the
//! following forms.
//!
//! - Values of sensitive keys wherever the key starts, including at the start of a line, in a list
//!   item, link, JSON, TOML, YAML, or an environment variable assignment. Values may be quoted,
//!   enclosed in escaped quotes inside a string, or unquoted.
//! - Values after sensitive `<key>` elements in XML plists and entire binary plists in command
//!   output.
//! - Values following sensitive command arguments.
//! - Passwords in URLs.
//! - Strings that look like secrets anywhere they appear, including API keys, GitHub tokens, JWTs,
//!   and Bearer and Basic credentials.
//! - Private key block contents, masked one line at a time.
//!
//! Excludes references such as `${GITHUB_TOKEN}`, Booleans, and numbers under count keys
//! (`maxTokens: 4096`). Each range stays within one line. Masking errs on the side of caution
//! because a click can reveal a value masked by mistake (docs/security-model.md).
//!
//! JSON, TOML, YAML, and Markdown front matter share a configuration tree format. In that tree,
//! `secrets` checks strings at any depth under a sensitive key, including API key fragments stored
//! in a list in `~/.claude.json`. Counting, masking, and revealing secrets use the same ranges for
//! a given text and format, so each index identifies the same value. `patterns.rs`
//! contains the regular expressions and word lists used for detection.

mod comments;
/// Secrets revealed only after processing escapes or line folding in TOML and YAML.
mod decoded;
/// Values that look like secrets but don't need masking.
mod harmless;
pub(crate) use comments::commented_json;
/// Finds secrets by JSON structure.
mod json;
/// Escape positions in JSON strings and sensitive fields still recognizable in malformed files.
mod json_text;
/// The regular expression type used for masking. Limits how many copies of the match cache are
/// retained.
mod pattern;
/// Regular expressions and word lists for identifying secrets.
mod patterns;
/// Arguments that supply values for `defaults` and `plutil` to write.
mod plist_command;
/// Fields printed by `plutil` and key-value pairs separated by arrows.
mod plist_print;
/// Keys and values written separately in plists.
mod plist_text;
/// Explicit defaults in shell variable references.
mod reference;
#[cfg(test)]
#[path = "../../tests/unit/redact.rs"]
mod tests;
mod toml_text;
/// Sensitive fields and multiline values still recognizable in malformed YAML files.
mod yaml_text;
pub(crate) use plist_text::BINARY as BINARY_PLIST;
pub(crate) use toml_text::damaged_toml;

use std::collections::HashSet;
use std::ops::Range;

use crate::{format::json::Node, model::Lang};

use harmless::{harmless, looks_encoded, plainly_not_a_secret_argument, sk_key};
use json::in_json;
use pattern::{Captures, Pattern, Present};
use patterns::{
    BARE, CURL, CURL_USER, CUT_SINGLE_QUOTED, FIND_SET, FLAG, HEADER, PEM_BEGIN, PEM_END, QUOTED,
    SCHEME, SINGLE_QUOTED, SK_KEY, TOKENS, URL_PASSWORD, WHOLE_LINE, place,
};

/// The same mask hides every value so its original length stays private.
pub(crate) const MASK: &str = "••••••••";

/// Returns sorted, nonoverlapping secret ranges in the file's text, each within a single line. When
/// parsing succeeds, `json` supplies the tree for additional checks by key name. `is_json`
/// indicates JSON source syntax, which also enables checks for escaped strings and sensitive fields
/// in malformed files.
pub(crate) fn secrets(text: &str, json: Option<&Node>, is_json: bool) -> Vec<Range<usize>> {
    let lang = if is_json { Lang::Json } else { Lang::Text };
    let mut found = Vec::new();
    collect(text, json, lang, &mut found);
    ordered(text, found)
}

/// Collects secrets in configuration. Uses the configuration tree to identify fields in valid JSON
/// and falls back to whole-line and multiline rules for malformed input.
fn collect(text: &str, json: Option<&Node>, lang: Lang, found: &mut Vec<Range<usize>>) {
    let strict_strings = matches!(lang, Lang::Json | Lang::Jsonc);
    let json_syntax = strict_strings || lang == Lang::Json5;
    if json_syntax && json.is_none() {
        // A malformed object's first field may immediately follow the opening brace. Start
        // line-anchored matching at the field.
        let fields = text.trim_start().strip_prefix('{').unwrap_or(text);
        let offset = text.len() - fields.len();
        found.extend(
            find_text(fields, Some(false))
                .into_iter()
                .map(|r| r.start + offset..r.end + offset),
        );
    } else {
        found.extend(find_text(text, (!json_syntax).then_some(json.is_none())));
    }
    if let Some(node) = json {
        in_json(node, None, found);
        if !strict_strings {
            decoded::find(text, node, found);
        }
    }
    if strict_strings {
        json_text::find(text, json.is_none(), found);
    }
}

/// Merges overlapping ranges, then splits multiline values into segments that can be shown
/// separately.
fn ordered(text: &str, found: Vec<Range<usize>>) -> Vec<Range<usize>> {
    merge(found)
        .into_iter()
        .flat_map(|range| line_by_line(text, range))
        .collect()
}

/// Splits a multiline secret in a TOML `"""` string into one segment per line because the full file
/// view masks each line separately. Drops empty segments.
fn line_by_line(text: &str, range: Range<usize>) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    // The start of this segment.
    let mut start = range.start;
    let inside = text.get(range.clone()).unwrap_or("");
    for (at, _) in inside.match_indices('\n') {
        // End the segment before the newline and start the next one after it.
        let end = range.start + at;
        if end > start {
            out.push(start..end);
        }
        start = end + 1;
    }
    // The last segment.
    if range.end > start {
        out.push(start..range.end);
    }
    out
}

/// Returns sorted, nonoverlapping byte ranges of secrets in `text`. Checks the original text,
/// including multiline values, without using a JSON parse tree.
pub(crate) fn find(text: &str) -> Vec<Range<usize>> {
    find_text(text, Some(true))
}

/// Finds secrets in the source text. Also masks YAML flow containers when no configuration tree is
/// available. Parsed containers keep a separate index for each leaf.
fn find_text(text: &str, yaml_containers: Option<bool>) -> Vec<Range<usize>> {
    let mut found = plist_text::find(text);
    // Scan once for patterns present in the text. Stop if none match.
    let present = FIND_SET.present(text);
    if !present.any() {
        return merge(found);
    }
    // Each key-value pattern has `key` and `value` groups. Count only values that fail the
    // `harmless` check. `&*BARE` dereferences first.
    for (at, pattern) in [
        (place::SINGLE_QUOTED, &*SINGLE_QUOTED),
        (place::CUT_SINGLE_QUOTED, &*CUT_SINGLE_QUOTED),
        (place::BARE, &*BARE),
        (place::WHOLE_LINE, &*WHOLE_LINE),
        (place::HEADER, &*HEADER),
    ] {
        if yaml_containers.is_none() && at == place::WHOLE_LINE {
            continue;
        }
        for caps in captures_if(&present, at, pattern, text) {
            let (Some(key), Some(value)) = (caps.name("key"), caps.name("value")) else {
                continue;
            };
            // A key after `${` names a variable in a reference. The following colon and equals sign
            // are reference operators, so this isn't a key-value pair. Check explicit defaults
            // separately below.
            if text[..key.range.start].ends_with("${") {
                continue;
            }
            if !harmless(key.text, value.text) {
                found.push(value.range);
            }
        }
    }
    if present.has(place::QUOTED) {
        quoted_fields(text, &mut found);
    }
    if let Some(yaml_containers) = yaml_containers
        && present.has(place::YAML_VALUE)
    {
        found.extend(yaml_text::find(text, yaml_containers));
    }
    // Defaults written in variable references, such as `${API_TOKEN:-abc}`.
    found.extend(reference::defaults(text, &present));
    if present.has(place::PLIST_WRITE) {
        plist_command::find(text, &mut found);
    }
    // Only one of the three capture groups matches the value after a flag each time.
    for caps in captures_if(&present, place::FLAG, &FLAG, text) {
        let argument = match caps.name("slashes") {
            Some(slashes) => quoted_value(text, slashes.range),
            None => caps
                .name("single")
                .or_else(|| caps.name("value"))
                .map(|value| value.range),
        };
        if let (Some(key), Some(value)) = (caps.name("key"), argument)
            && !plainly_not_a_secret_argument(key.text, &text[value.clone()])
        {
            found.push(value);
        }
    }
    // Treat a URL password as the value of a `password` key so references such as `${TOKEN}` stay
    // visible.
    for caps in captures_if(&present, place::URL_PASSWORD, &URL_PASSWORD, text) {
        if let Some(value) = caps.name("value")
            && !harmless("password", value.text)
        {
            found.push(value.range);
        }
    }
    for curl in captures_if(&present, place::CURL, &CURL, text) {
        if let Some(command) = curl.whole() {
            let passwords = curl_passwords(command.text);
            let start = command.range.start;
            found.extend(
                passwords
                    .into_iter()
                    .map(|r| start + r.start..start + r.end),
            );
        }
    }
    for caps in captures_if(&present, place::SCHEME, &SCHEME, text) {
        // Always mask the token after `Bearer`.
        if let Some(value) = caps.name("value") {
            found.push(value.range);
        }
        // Ordinary words follow `basic` far more often than credentials do. Mask only values that
        // look encoded.
        if let Some(value) = caps.name("basic")
            && looks_encoded(value.text)
        {
            found.push(value.range);
        }
    }
    // Find strings that look like secrets and each line in a private key block.
    if present.has(place::TOKENS) {
        found.extend(TOKENS.find_iter(text));
    }
    if present.has(place::SK_KEY) {
        found.extend(SK_KEY.find_iter(text).filter_map(|key| sk_key(text, key)));
    }
    if present.has(place::PEM_BEGIN) {
        found.extend(private_key_lines(text));
    }
    // Merge overlapping matches when different patterns find parts of the same value.
    merge(found)
}

/// Finds the double-quoted values of sensitive keys.
fn quoted_fields(text: &str, found: &mut Vec<Range<usize>>) {
    // The quotes that end the values so far.
    let mut closing = HashSet::new();
    // The search goes on at the quote, because a value can start with another key.
    let mut at = 0;
    while let Some(caps) = QUOTED.captures_at(text, at)
        && let (Some(key), Some(slashes)) = (caps.name("key"), caps.name("slashes"))
    {
        at = slashes.range.end;
        // The value before ends with a name, as in `password="abc token=" next`.
        if closing.contains(&at) && ends_a_string(&text[at + 1..]) {
            continue;
        }
        // If nothing closes the quote, either the value is cut or the quote itself closes a string
        // that ends with a name, as in `"#token="`.
        let opens = |value: &Range<usize>| {
            at > slashes.range.start
                || text[value.end..].starts_with('"')
                || !inside_a_string(text, at)
        };
        let Some(value) = quoted_value(text, slashes.range.clone()).filter(opens) else {
            continue;
        };
        let rest = text[value.end..].trim_start_matches('\\');
        closing.insert(text.len() - rest.len());
        if !text[..key.range.start].ends_with("${") && !harmless(key.text, &text[value.clone()]) {
            found.push(value);
        }
    }
}

/// Checks whether `rest`, the text after a quote, starts with what usually follows a string.
fn ends_a_string(rest: &str) -> bool {
    let follows = |c: char| c.is_whitespace() || ",;)}]\\'`|&>".contains(c);
    rest.chars().next().is_none_or(follows)
}

/// Checks whether a string is still open at byte `at`, judging by the quotes before it on its line.
fn inside_a_string(text: &str, at: usize) -> bool {
    let line = text[..at].rfind('\n').map_or(0, |end| end + 1);
    let (mut open, mut escaped) = (false, false);
    for byte in text[line..at].bytes() {
        open ^= byte == b'"' && !escaped;
        escaped = byte == b'\\' && !escaped;
    }
    open
}

/// Returns the passwords after the colon in the account arguments of a `curl` command. One command
/// can supply both server and proxy accounts.
fn curl_passwords(command: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    // The search goes on inside each password, because a quote that nothing closes can reach into
    // the next option.
    let mut at = 0;
    while let Some(caps) = CURL_USER.captures_at(command, at) {
        let Some(option) = caps.whole() else { break };
        let password = if let Some(slashes) = caps.name("account") {
            quoted_value(command, slashes.range).and_then(|account| {
                let (user, _) = command[account.clone()].split_once(':')?;
                let password = account.start + user.len() + 1..account.end;
                (!user.contains(char::is_whitespace)).then_some(password)
            })
        } else if let Some(slashes) = caps.name("slashes") {
            quoted_value(command, slashes.range)
        } else {
            let value = ["single", "quoted", "value"]
                .into_iter()
                .find_map(|name| caps.name(name));
            value.map(|value| value.range)
        };
        at = password
            .as_ref()
            .map_or(option.range.end, |password| password.start);
        found.extend(password.filter(|password| !harmless("password", &command[password.clone()])));
    }
    found
}

/// Returns the value that a double quote opens. `slashes` is the range of the backslashes before
/// that quote. Nested JSON doubles the backslashes at each level and adds one for the quote, so
/// their number is 0, 1, 3, 7 and so on. Any other number belongs to a string that ends there.
///
/// A quote inside the value has one more level of backslashes than the quotes around it, and a
/// backslash that the value ends with adds a full set of its own. Every other quote ends the value,
/// and so does the end of the line.
fn quoted_value(text: &str, slashes: Range<usize>) -> Option<Range<usize>> {
    let (start, slashes) = (slashes.end + 1, slashes.len());
    if !(slashes + 1).is_power_of_two() {
        return None;
    }
    // The number of backslashes just before the current byte.
    let mut run = 0;
    for (at, byte) in text.bytes().enumerate().skip(start) {
        match byte {
            b'\\' => {
                run += 1;
                continue;
            }
            b'"' => {
                let own = run % (2 * slashes + 2);
                if own <= slashes {
                    return Some(start..at - own);
                }
                if own <= 2 * slashes {
                    return Some(start..at);
                }
            }
            b'\n' => return Some(start..at),
            _ => {}
        }
        run = 0;
    }
    Some(start..text.len())
}

/// Returns every match of `pattern` in `text` with its capture groups. `present` records which
/// patterns matched, and `at` is the index of this pattern in the set. If it didn't match, returns
/// an empty iterator without running the pattern.
fn captures_if<'t>(
    present: &Present,
    at: usize,
    pattern: &'static Pattern,
    text: &'t str,
) -> impl Iterator<Item = Captures<'t>> {
    present
        .has(at)
        .then(|| pattern.captures_iter(text))
        .into_iter()
        .flatten()
}

/// Returns the first heading in the Markdown body with secrets masked. All report headings come
/// from here, so a full scan and rereading one file produce the same result.
pub(crate) fn heading(text: &str) -> Option<String> {
    crate::format::markdown::first_heading(text).map(|heading| mask(&heading))
}

/// Masks recognizable secrets in headings and other short text. Structured files also use
/// format-specific rules to locate sensitive fields.
pub fn mask(text: &str) -> String {
    mask_start(text, text.len())
}

/// Masks the text and returns its beginning, up to byte `end` of the original. Masks a secret in
/// full if it goes on after that.
pub(crate) fn mask_start(text: &str, end: usize) -> String {
    let mut out = String::with_capacity(end);
    // The end of the previous secret.
    let mut last = 0;
    for r in find(text).into_iter().take_while(|r| r.start < end) {
        out.push_str(&text[last..r.start]);
        out.push_str(MASK);
        last = r.end;
    }
    out.push_str(text.get(last..end).unwrap_or_default());
    out
}

/// Returns each nonempty line between BEGIN and END in a private key block, trimmed on both ends. A
/// key can also fit on one line with literal `\n` separators (a backslash and an n, as in a JSON
/// string). In that case, the text between BEGIN and END counts as one range.
fn private_key_lines(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    // Whether we're between BEGIN and END.
    let mut inside = None;
    // The byte offset of this line in the full text.
    let mut start = 0;
    for line in text.split('\n') {
        let begin = PEM_BEGIN.find(line);
        let end = PEM_END.find(line);
        if let Some(begin) = begin {
            // Start after BEGIN and stop at END on the same line or at the end of the line if END
            // is missing.
            let stop = end.as_ref().map_or(line.len(), |end| end.start);
            if stop > begin.end {
                out.push(start + begin.end..start + stop);
            }
            // Without END on this line, the block continues on the following lines.
            if end.is_none() {
                inside.get_or_insert(start + begin.start);
            } else {
                inside = None;
            }
        } else if end.is_some() {
            inside = None;
        } else if inside.is_some() {
            let body = line.trim();
            if !body.is_empty() {
                // Start at the first non-whitespace character.
                let at = start + (line.len() - line.trim_start().len());
                out.push(at..at + body.len());
            }
        }
        // The next line starts after this line's `\n`.
        start += line.len() + 1;
    }
    // If a truncated private key has no end marker, mask the start marker too.
    if let Some(begin) = inside {
        out.extend(line_by_line(text, begin..text.len()));
    }
    out
}

/// Sorts the ranges and merges any that overlap or touch.
pub(crate) fn merge(mut ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    ranges.sort_by_key(|r| (r.start, r.end));
    let mut out: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
    for r in ranges {
        match out.last_mut() {
            // If this range starts at or before the end of the previous range, merge the two.
            Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
            _ => out.push(r),
        }
    }
    out
}
