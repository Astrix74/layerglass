use super::{of, tagged, task, written};
use crate::model::Speaker;

#[test]
fn mail_from_another_agent_and_program_messages_are_not_the_user() {
    assert_eq!(of("──── From: worker ────\nDone"), Some(Speaker::Agent));
    for text in [
        "Continue where you left off.",
        "Continue where you left off. Retry with the same models you were using.",
        "Tool loaded.",
        "<task-notification>\n<task-id>1</task-id>",
        "<environment_context>cwd</environment_context>",
    ] {
        assert_eq!(of(text), Some(Speaker::Automatic), "{text}");
    }
}

#[test]
fn an_orca_brief_comes_from_another_agent_and_only_its_task_is_shown() {
    let brief = "You are working inside Orca, a multi-agent IDE. You are a dispatched worker.\n\n\
        === CLI COMMANDS ===\norca ask\n\n=== TASK ===\n\nFix the title\n\n=== TASK ===\nKeep this as written";
    assert_eq!(of(brief), Some(Speaker::Agent));
    assert_eq!(
        task(brief),
        Some("Fix the title\n\n=== TASK ===\nKeep this as written")
    );
    for text in [
        "Continue",
        "=== TASK ===\nFix the title",
        "You are working inside Orca, a multi-agent IDE. What does this prompt mean?",
        "You are working inside Orca, a multi-agent IDE. You are a dispatched worker.\nNo task",
    ] {
        assert_eq!(task(text), None, "{text}");
    }
}

#[test]
fn a_letter_keeps_its_words_and_drops_the_notes_for_the_agent() {
    let head =
        "──── From: worker (worker_done) ────\nSubject: Done\nI made two changes\n\n[1] Title";
    let notes = "\n[Payload: {\"taskId\":\"t\"}]\n[Reply: orca orchestration reply --id m --body '...']\n\
        ────────\n\n[Agent mail. Status never wakes: end your turn]";
    assert_eq!(written(&format!("{head}{notes}")), head);
    assert_eq!(written(head), head);
    assert_eq!(
        written("Ordinary text\n[Reply: orca x]"),
        "Ordinary text\n[Reply: orca x]"
    );
}

#[test]
fn ordinary_words_are_left_to_the_tool() {
    for text in [
        "You are working inside Orca, a multi-agent IDE. What does this prompt mean?",
        "Continue",
        "Continue where you left off. Then fix the tests",
        "<div>fix this tag</div>",
        "From: me",
    ] {
        assert_eq!(of(text), None, "{text}");
    }
}

#[test]
fn a_tag_gives_its_words_and_an_open_tag_gives_nothing() {
    assert_eq!(tagged("<a>1</a><b> 2 </b>", "b"), Some("2"));
    assert_eq!(tagged("<b>2", "b"), None);
}
