//! OpenCode policies match the full resource name with either slash direction. Only Windows ignores
//! case. <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/util/wildcard.ts>

/// An asterisk matches any length and a question mark matches one UTF-16 code unit. A trailing
/// space and asterisk can be omitted together.
pub(super) fn matches(input: &str, pattern: &str) -> bool {
    const STAR: u16 = b'*' as u16;
    const ONE: u16 = b'?' as u16;
    if pattern == "*" {
        return true;
    }
    if !cfg!(windows) && !pattern.contains(['*', '?', '\\']) && !input.contains('\\') {
        return input == pattern;
    }
    let units = |text: &str| {
        let mut text = text.replace('\\', "/");
        if cfg!(windows) {
            text = text.to_lowercase();
        }
        text.encode_utf16().collect::<Vec<_>>()
    };
    let input = units(input);
    let pattern = units(pattern);
    let (mut i, mut j) = (0, 0);
    let mut star = None;
    while i < input.len() {
        match pattern.get(j).copied() {
            Some(STAR) => {
                j += 1;
                star = Some((i, j));
            }
            Some(ch) if ch == ONE || ch == input[i] => {
                i += 1;
                j += 1;
            }
            _ => {
                let Some((start, after)) = star else {
                    return false;
                };
                i = start + 1;
                j = after;
                star = Some((i, j));
            }
        }
    }
    let rest = &pattern[j..];
    rest.strip_suffix(&[b' ' as u16, STAR])
        .unwrap_or(rest)
        .iter()
        .all(|&ch| ch == STAR)
}
