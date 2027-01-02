use super::{Line, split};

fn lines(text: &[u8], longest: u64) -> (Vec<String>, u64) {
    let mut out = Vec::new();
    let next = split(text, 100, longest, |line| {
        out.push(match line {
            Line::Text(text, super::Span::Line { at, .. }) => format!("{at}:{text}"),
            Line::Text(_, super::Span::Row(_)) => unreachable!(),
            Line::Damaged => "damaged".to_owned(),
        });
        true
    });
    (out, next.unwrap())
}

#[test]
fn an_unfinished_line_waits_for_the_next_read() {
    let (found, next) = lines(b"one\r\n\ntwo\nthr", 64);
    assert_eq!(found, ["100:one", "106:two"]);
    assert_eq!(next, 110);
}

#[test]
fn a_line_that_is_too_long_is_skipped_and_the_next_one_is_read() {
    let (found, next) = lines(b"0123456789abcdef\nshort\n", 8);
    assert_eq!(found, ["damaged", "117:short"]);
    assert_eq!(next, 123);
}

#[test]
fn a_long_line_still_being_written_is_not_damaged() {
    let (found, next) = lines(b"ok\n0123456789abcdef", 8);
    assert_eq!(found, ["100:ok"]);
    assert_eq!(next, 103);
}

#[test]
fn text_that_is_not_utf8_is_damaged() {
    assert_eq!(lines(b"\xff\xfe\nok\n", 64).0, ["damaged", "103:ok"]);
}

#[test]
fn reading_stops_when_asked() {
    let next = split(&b"one\ntwo\n"[..], 0, 64, |_| false);
    assert_eq!(next.unwrap(), 4);
}
