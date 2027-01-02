//! The native editor uses UTF-16 positions in the masked text to place annotations.
use super::*;

fn key(at: Range<usize>, name: &str) -> Spot {
    Spot {
        at,
        kind: MarkKind::Key,
        key: Some(name.into()),
        note: None,
        defines: None,
        item: None,
    }
}

#[test]
fn masked_offsets_are_stable_for_nested_ranges_unicode_and_multiple_lines() {
    let text = "😀密abc字\n@hidden.md @ok.md\n";
    let refs = crate::format::markdown::refs(text);
    let hidden = text.find("@hidden").unwrap();
    let secret = [7..10, hidden..hidden + "@hidden.md".len()];
    let spots = [
        key(10..13, "last"),
        key(0..13, "whole"),
        key(0..4, "start"),
        key(5..6, "partial"),
    ];
    let (shown, marks) = masked_view(text, &secret, &refs, &spots, |reference| {
        assert_eq!(reference.target, "ok.md");
        Some(Target {
            kind: MarkKind::Import,
            item: None,
            file: None,
        })
    });
    assert_eq!(shown, format!("😀密{MASK}字\n{MASK} @ok.md\n"));
    let width = utf16(MASK);
    let actual: Vec<_> = marks
        .iter()
        .map(|m| (m.line, m.start, m.end, m.key.as_deref(), m.secret))
        .collect();
    assert_eq!(
        actual,
        [
            (1, 0, 4 + width, Some("whole"), None),
            (1, 0, 2, Some("start"), None),
            (1, 2, 3, Some("partial"), None),
            (1, 3, 3 + width, None, Some(0)),
            (1, 3 + width, 4 + width, Some("last"), None),
            (2, 0, width, None, Some(1)),
            (2, width + 1, width + 7, None, None),
        ]
    );
}
