//! Claude Code puts pasted text inside numbered tags, with the user's own typing before and after.
//! The format is based on sessions written locally by version 2.1.358.

use super::Envelope;

const OPEN: &str = "<pasted_content id=\"";

/// Checks for pasted content.
pub(super) fn has_envelope(text: &str) -> bool {
    text.contains(OPEN)
}

/// Matches a closing tag with the same number so other tags inside the paste don't end it early.
/// Preserves the original text when tags don't pair up.
pub(super) fn parse(text: &str) -> Option<Envelope> {
    let mut envelope = Envelope::default();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once(OPEN) {
        let (id, inner) = after.split_once("\">")?;
        let (pasted, tail) = inner.split_once(&format!("</pasted_content id=\"{id}\">"))?;
        envelope.request.push_str(before);
        envelope.pasted.push(pasted.trim().to_owned());
        rest = tail;
    }
    envelope.request.push_str(rest);
    envelope.request = envelope.request.trim().to_owned();
    Some(envelope)
}
