//! When a user answers a question in the app, Codex puts the question and answer in the same tag.
//! See `codex-rs/context-fragments/src/answered_question.rs` at
//! <https://github.com/openai/codex/tree/cfbdbdcc4a6308425c91e70d30fca332f1bdd530>.

use super::Envelope;
use serde::Deserialize;

/// The start of the tag. Omits the closing angle bracket because older versions include an ID in
/// the tag.
pub(in crate::sessions) const OPEN: &str = "<send_user_message_question_reply";
const CLOSE: &str = "</send_user_message_question_reply>";

/// A question and its answer. The tool writes the question, so only the answer is the user's own
/// text.
#[derive(Deserialize)]
pub(super) struct Answer {
    pub question: String,
    pub answer: String,
}

/// The app can return one or several answers at a time.
#[derive(Deserialize)]
#[serde(untagged)]
enum Replies {
    Several(Vec<Answer>),
    One(Answer),
}

/// Treats the text inside the tag as the answer when it isn't JSON.
pub(super) fn parse(text: &str) -> Option<Envelope> {
    let (_, inner) = text.trim().strip_prefix(OPEN)?.split_once('>')?;
    let inner = inner.strip_suffix(CLOSE).unwrap_or(inner).trim();
    let mut envelope = Envelope::default();
    match serde_json::from_str(inner) {
        Ok(Replies::Several(answers)) => envelope.answers = answers,
        Ok(Replies::One(answer)) => envelope.answers.push(answer),
        Err(_) => envelope.request = inner.to_owned(),
    }
    Some(envelope)
}
