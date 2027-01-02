use super::parse;

#[test]
fn utc_times_become_unix_milliseconds() {
    assert_eq!(parse("1970-01-01T00:00:00Z"), Some(0));
    assert_eq!(parse("2026-12-27T08:00:00.123Z"), Some(1_798_358_400_123));
    assert_eq!(parse("2024-02-29T23:59:59.5Z"), Some(1_709_251_199_500));
    assert_eq!(parse("2000-03-01T00:00:00.000000Z"), Some(951_868_800_000));
}

#[test]
fn other_forms_give_no_time() {
    for text in [
        "",
        "2026-12-27",
        "2026-12-27T08:00:00+09:00",
        "2026-13-01T00:00:00Z",
        "T:Z",
        "2026-1x-01T00:00:00Z",
    ] {
        assert_eq!(parse(text), None, "{text}");
    }
}
