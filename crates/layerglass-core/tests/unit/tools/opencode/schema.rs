use super::*;
use crate::tools::opencode::texts::TEXTS;

#[test]
fn every_documented_setting_has_a_rule() {
    for key in TEXTS.settings[0].1.keys() {
        assert_eq!(
            RULES
                .iter()
                .filter(|(name, _, _)| *name == key.written)
                .count(),
            1,
            "{}",
            key.written
        );
    }
}

#[test]
fn every_terminal_setting_has_a_rule() {
    for key in TEXTS.settings[1].1.keys() {
        assert_eq!(
            TERMINAL
                .iter()
                .filter(|(name, _)| *name == key.written)
                .count(),
            1,
            "{}",
            key.written
        );
    }
}
