use super::*;

#[test]
fn the_working_folder_comes_from_a_session_meta_first_line() {
    let line = br#"{"timestamp":"2026-11-01T10:00:00Z","type":"session_meta","payload":{"id":"x","cwd":"/Users/you/work/app","base_instructions":{"text":"long"}}}
{"type":"response_item","payload":{"cwd":"/elsewhere"}}
"#;
    assert_eq!(cwd_of(line).as_deref(), Some("/Users/you/work/app"));
}

#[test]
fn a_first_line_cut_short_still_gives_the_folder_written_before_the_cut() {
    let line = br#"{"type":"session_meta","payload":{"cwd":"/Users/you/app","base_instructions":{"text":"this goes on for kilob"#;
    assert_eq!(cwd_of(line).as_deref(), Some("/Users/you/app"));
}

#[test]
fn escapes_are_undone_and_a_key_inside_a_string_is_not_a_key() {
    let line = br#"{"type":"session_meta","payload":{"note":"say \"cwd\": \"/nope\"","cwd":"\/Users\/you\/\u5de5\u4f5c"}}"#;
    assert_eq!(cwd_of(line).as_deref(), Some("/Users/you/工作"));
}

#[test]
fn only_direct_payload_cwd_identifies_the_project() {
    assert_eq!(
        cwd_of(br#"{"type":"session_meta","payload":{"\u0063wd":"/actual"}}"#).as_deref(),
        Some("/actual")
    );
    assert_eq!(
        cwd_of(
            br#"{"type":"session_meta","payload":{"metadata":[{"cwd":"/other"}],"cwd":"/actual"}}"#
        )
        .as_deref(),
        Some("/actual")
    );
    assert_eq!(
        cwd_of(br#"{"type":"session_meta","payload":{},"cwd":"/other"}"#),
        None
    );
    assert_eq!(
        cwd_of(
            br#"{"metadata":{"type":"session_meta"},"type":"other","payload":{"cwd":"/other"}}"#
        ),
        None
    );
}

#[test]
fn only_a_session_meta_line_counts() {
    assert_eq!(
        cwd_of(br#"{"type":"response_item","payload":{"cwd":"/x"}}"#),
        None
    );
    assert_eq!(
        cwd_of(br#"{"type":"session_meta","payload":{"id":"x"}}"#),
        None
    );
    assert_eq!(
        cwd_of(br#"{"type":"session_meta","payload":{"cwd":7}}"#),
        None
    );
    assert_eq!(cwd_of(b"not json at all"), None);
    assert_eq!(cwd_of(b""), None);
}
