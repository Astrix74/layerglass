//! Decodes Base64 system preference strings as TOML. Passes them to the configuration parser only
//! after checking the encoded length, decoded length, and UTF-8 validity.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use crate::fs::read_scope::MAX_FILE_BYTES;
use crate::model::FileState;
use crate::sources::preferences::{MAX_ENCODED_BYTES, PreferenceValue};
use crate::sources::text::Read;

/// Decodes a preference value already retrieved. Missing values, type mismatches, and encoding
/// errors yield no text. Oversized values retain their size status.
pub(super) fn read(value: Option<PreferenceValue>) -> Read {
    let Some(encoded) = value.and_then(|value| value.value) else {
        return Read::blocked(FileState::Unreadable, 0);
    };
    let size = encoded.len() as u64;
    if encoded.len() > MAX_ENCODED_BYTES {
        return Read::blocked(FileState::TooLarge, size);
    }
    // STANDARD requires correct padding and rejects whitespace, invalid characters, and nonzero
    // trailing bits.
    let Ok(decoded) = STANDARD.decode(encoded) else {
        return Read::blocked(FileState::InvalidPreference, size);
    };
    if decoded.len() as u64 > MAX_FILE_BYTES {
        return Read::blocked(FileState::TooLarge, size);
    }
    match String::from_utf8(decoded) {
        Ok(text) => Read::text(text, size),
        Err(_) => Read::blocked(FileState::InvalidPreference, size),
    }
}
