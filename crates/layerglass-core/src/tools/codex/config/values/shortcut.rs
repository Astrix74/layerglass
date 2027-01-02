//! Terminal shortcut syntax. A single invalid keystroke in `tui.keymap` prevents Codex from reading
//! the entire configuration. See
//! <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/tui_keymap.rs#L669>.

#[cfg(test)]
#[path = "../../../../../tests/unit/tools/codex/shortcut.rs"]
mod tests;

const KEYS: [&str; 22] = [
    "enter",
    "return",
    "tab",
    "backspace",
    "esc",
    "escape",
    "delete",
    "del",
    "up",
    "down",
    "left",
    "right",
    "home",
    "end",
    "page-up",
    "pageup",
    "pgup",
    "page-down",
    "pagedown",
    "pgdn",
    "space",
    "spacebar",
];

/// Checks whether Codex can read the shortcut. Accepts a single keystroke, two successive
/// keystrokes separated by a space, or `leader` followed by a keystroke.
pub(super) fn is_readable(text: &str) -> bool {
    let strokes: Vec<_> = text.split_whitespace().collect();
    match strokes.as_slice() {
        [first, second] => {
            (first.eq_ignore_ascii_case("leader") || is_stroke(first)) && is_stroke(second)
        }
        [one] => !one.eq_ignore_ascii_case("leader") && is_stroke(one),
        _ => false,
    }
}

/// A single keystroke starts with any modifiers joined by `-` and ends with the key name. Modifiers
/// can't repeat.
fn is_stroke(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let mut segments = lower
        .split('-')
        .filter(|segment| !segment.is_empty())
        .peekable();
    let mut used = Vec::new();
    while let Some(modifier) = segments.peek().and_then(|segment| modifier(segment)) {
        if used.contains(&modifier) {
            return false;
        }
        used.push(modifier);
        segments.next();
    }
    let key: Vec<_> = segments.collect();
    !key.iter().any(|segment| modifier(segment).is_some()) && is_key(&key.join("-"))
}

/// Returns the canonical name of a modifier.
fn modifier(segment: &str) -> Option<&'static str> {
    match segment {
        "ctrl" | "control" => Some("ctrl"),
        "alt" | "option" => Some("alt"),
        "shift" => Some("shift"),
        "super" | "cmd" | "command" => Some("super"),
        _ => None,
    }
}

/// Unicode 16.0.0 code point ranges for the Format (Cf) category. See
/// <https://www.unicode.org/Public/16.0.0/ucd/UnicodeData.txt>.
const FORMAT: &[(u32, u32)] = &[
    (0xad, 0xad),
    (0x600, 0x605),
    (0x61c, 0x61c),
    (0x6dd, 0x6dd),
    (0x70f, 0x70f),
    (0x890, 0x891),
    (0x8e2, 0x8e2),
    (0x180e, 0x180e),
    (0x200b, 0x200f),
    (0x202a, 0x202e),
    (0x2060, 0x2064),
    (0x2066, 0x206f),
    (0xfeff, 0xfeff),
    (0xfff9, 0xfffb),
    (0x110bd, 0x110bd),
    (0x110cd, 0x110cd),
    (0x13430, 0x1343f),
    (0x1bca0, 0x1bca3),
    (0x1d173, 0x1d17a),
    (0xe0001, 0xe0001),
    (0xe0020, 0xe007f),
];

/// Accepts a single visible character, a named key, or F1 through F24. See
/// <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/tui_keymap.rs#L49-L55>.
fn is_key(key: &str) -> bool {
    key == "minus"
        || KEYS.contains(&key)
        || key.parse().is_ok_and(|letter: char| {
            !letter.is_control()
                && !FORMAT
                    .iter()
                    .any(|&(start, end)| (start..=end).contains(&(letter as u32)))
        })
        || key
            .strip_prefix('f')
            .and_then(|number| number.parse().ok())
            .is_some_and(|number: u8| (1..=24).contains(&number))
}
