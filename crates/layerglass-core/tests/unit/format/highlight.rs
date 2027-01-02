use super::*;
use crate::model::TokenKind as K;

/// Uses each highlighted span's UTF-16 columns to extract its line number, original text, and type
/// for assertions in each language.
pub(super) fn colours(lang: Lang, text: &str) -> Vec<(u32, &str, TokenKind)> {
    let lines: Vec<&str> = text.split('\n').collect();
    tokens(lang, text)
        .into_iter()
        .map(|t| {
            let line = lines[t.line as usize - 1];
            let (start, end) = (byte_at(line, t.start), byte_at(line, t.end));
            (t.line, &line[start..end], t.kind)
        })
        .collect()
}

/// Converts a UTF-16 column to a UTF-8 byte offset within the line.
fn byte_at(line: &str, column: u32) -> usize {
    let mut units = 0;
    for (at, c) in line.char_indices() {
        if units >= column as usize {
            return at;
        }
        units += c.len_utf16();
    }
    line.len()
}

/// Checks that every span lies within its original line, has positive length, and follows the
/// preceding span without overlap.
pub(super) fn assert_well_formed(lang: Lang, text: &str) {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut last = (0, 0);
    for t in tokens(lang, text) {
        let line = lines
            .get((t.line as usize).wrapping_sub(1))
            .unwrap_or_else(|| panic!("{t:?} is on no line of {text:?}"));
        let width = line.encode_utf16().count() as u32;
        assert!(
            t.start < t.end && t.end <= width,
            "{t:?} doesn't fit its line in {text:?}"
        );
        assert!(
            (t.line, t.start) >= last,
            "{t:?} overlaps or comes before the token ending at {last:?} in {text:?}"
        );
        last = (t.line, t.end);
    }
}

/// Shortens the text at each character boundary and tokenizes every prefix to simulate a partially
/// written file.
pub(super) fn assert_every_prefix_well_formed(lang: Lang, text: &str) {
    for cut in (0..=text.len()).filter(|&n| text.is_char_boundary(n)) {
        assert_well_formed(lang, &text[..cut]);
    }
}

fn span(start: usize, end: usize, kind: TokenKind) -> Span {
    Span { start, end, kind }
}

fn positions(text: &str, spans: Vec<Span>) -> Vec<(u32, u32, u32)> {
    by_line(text, spans)
        .into_iter()
        .map(|t| (t.line, t.start, t.end))
        .collect()
}

#[test]
fn plain_text_gets_no_colours() {
    assert!(
        tokens(
            Lang::Text,
            "# not a heading\n\"not a string\" // nor a comment"
        )
        .is_empty()
    );
}

#[test]
fn a_span_over_several_lines_becomes_one_token_per_line_and_skips_empty_lines() {
    let text = "a /* one\n\n  two */ b";
    assert_eq!(
        positions(text, vec![span(2, 18, K::Comment)]),
        [(1, 2, 8), (3, 0, 8)]
    );
}

#[test]
fn columns_count_utf16_units_so_a_chinese_character_is_one_and_an_emoji_two() {
    // `名字` takes 6 UTF-8 bytes and 2 UTF-16 code units. `😀` takes 4 bytes and 2 code units.
    let text = "名字😀 = 1\n😀x";
    let one = text.find('1').expect("1");
    let x = text.find('x').expect("x");
    assert_eq!(
        positions(
            text,
            vec![span(one, one + 1, K::Number), span(x, x + 1, K::Key)]
        ),
        [(1, 7, 8), (2, 2, 3)]
    );
}

#[test]
fn overlapping_spans_are_cut_so_tokens_never_overlap() {
    assert_eq!(
        positions("abcdefgh", vec![span(3, 8, K::String), span(0, 5, K::Key)]),
        [(1, 0, 5), (1, 5, 8)]
    );
}

#[test]
fn a_position_inside_a_character_moves_past_it_instead_of_failing() {
    // The UTF-8 encoding of é takes two bytes. An end position between them should extend to the
    // end of the character.
    assert_eq!(positions("éa", vec![span(0, 1, K::String)]), [(1, 0, 1)]);
    assert!(positions("é", vec![span(1, 9, K::String)]).is_empty());
}
