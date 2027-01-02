use super::*;

#[test]
fn the_table_reads_every_context_and_action_in_both_languages() {
    assert!(
        KEYBINDINGS.contexts.len() >= 20,
        "{}",
        KEYBINDINGS.contexts.len()
    );
    assert!(
        KEYBINDINGS.actions.len() >= 100,
        "{}",
        KEYBINDINGS.actions.len()
    );
    for (name, sentence) in KEYBINDINGS.contexts.iter().chain(&KEYBINDINGS.actions) {
        assert!(!sentence.en.is_empty() && !sentence.zh.is_empty(), "{name}");
    }
    assert_eq!(
        context_sentence("Chat").map(|s| s.en.is_empty()),
        Some(false)
    );
    assert!(action_sentence("chat:submit").is_some());
    // A keyboard shortcut bound to a custom command has no description for that action.
    assert!(action_sentence("command:release-notes").is_none());
}

#[test]
fn the_docs_link_opens_the_keybindings_page_in_each_language() {
    let docs = docs().expect("the table reads");
    assert_eq!(docs.en, "https://code.claude.com/docs/en/keybindings");
    assert_eq!(docs.zh, "https://code.claude.com/docs/zh-CN/keybindings");
}
