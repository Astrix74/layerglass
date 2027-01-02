use super::*;

#[test]
fn toml_numbers_keep_their_exact_kind() {
    for (written, value) in [
        ("1_000", Plain::from(1000)),
        ("+5", Plain::from(5)),
        ("-3", Plain::from(-3)),
        ("0xFF", Plain::from(255)),
        ("0o17", Plain::from(15)),
        ("0b11", Plain::from(3)),
        ("9223372036854775807", Plain::from(i64::MAX)),
        ("1e3", Plain::from(1000.0)),
        ("1.0", Plain::from(1.0)),
        ("inf", Plain::Null),
        ("-nan", Plain::Null),
    ] {
        assert_eq!(number(written), value, "{written}");
    }
}
