use super::*;

#[test]
fn a_kind_name_with_other_words_narrows_to_that_kind_in_either_language() {
    let q = read_query("mcp linear");
    assert_eq!(q.terms, ["linear"]);
    assert_eq!(q.kinds, [KindId::Mcp, KindId::CodexMcp]);
    assert!(q.tools.is_empty() && !q.listing);
    let q = read_query("技能 linear");
    assert_eq!(q.kinds, [KindId::Skills, KindId::CodexSkills]);
    // Official Chinese names from the kind catalog can also restrict the search scope.
    assert_eq!(
        read_query("子代理 rev").kinds,
        [KindId::Subagents, KindId::CodexSubagents]
    );
}

#[test]
fn a_narrowing_word_alone_is_just_a_word_and_two_of_them_are_a_listing() {
    let q = read_query("mcp");
    assert_eq!(q.terms, ["mcp"]);
    assert!(q.kinds.is_empty() && !q.listing);
    let q = read_query("claude mcp");
    assert!(q.terms.is_empty() && q.listing);
    assert_eq!(q.tools, [ToolId::ClaudeCode]);
}

#[test]
fn file_text_is_searched_with_the_words_as_typed_unless_a_kind_narrows() {
    let q = read_query("规则：");
    assert_eq!(q.terms, ["规则:"]);
    assert_eq!(q.file_words, ["规则："]);
    let q = read_query("ＡＢＣ");
    assert_eq!(q.terms, ["abc"]);
    assert_eq!(q.file_words, ["ＡＢＣ"]);
    // A tool name restricts file searches to that tool. A kind name restricts searches to the
    // corresponding items.
    assert_eq!(read_query("claude rust").file_words, ["rust"]);
    assert!(read_query("mcp linear").file_words.is_empty());
}
