use super::*;

#[test]
fn shortcuts_follow_the_official_spelling() {
    for text in [
        "a",
        "ctrl-a",
        "Ctrl-Shift-A",
        "cmd-option-enter",
        "ctrl-x ctrl-s",
        "leader c",
        "page-down",
        "shift-pgup",
        "ctrl-minus",
        "f24",
        "?",
        "界",
    ] {
        assert!(is_readable(text), "{text}");
    }
    for text in [
        "",
        " ",
        "-",
        "ctrl",
        "ctrl+a",
        "ctrl-ctrl-a",
        "ctrl-control-a",
        "a-ctrl",
        "ctrl-x ctrl-y ctrl-z",
        "leader",
        "leader c d",
        "f0",
        "f25",
        "enterr",
    ] {
        assert!(!is_readable(text), "{text}");
    }
}
