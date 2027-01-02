//! Comparison keys for mount paths. APFS on macOS accepts canonically equivalent Unicode spellings
//! and ignores case by default, so paths are folded before comparison. Foundation string
//! conversions don't query the file system. See
//! <https://developer.apple.com/documentation/foundation/nsstring>.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;

/// Converts an absolute path to a comparison key. Rejects paths that can't be represented
/// losslessly. Actual reads always use the original path. The comparison key never reaches the file
/// system.
pub(super) fn key(path: &Path) -> Option<PathBuf> {
    let text = path.to_str()?;
    if !path.is_absolute() || text.contains('\0') {
        return None;
    }
    // Most paths are ASCII. Folding them directly avoids creating Foundation objects at each level.
    if text.is_ascii() {
        return Some(PathBuf::from(if cfg!(target_os = "macos") {
            text.to_ascii_lowercase()
        } else {
            text.to_owned()
        }));
    }
    let text = folded(text);
    // HFS+ ignores Unicode format control characters and APFS uses newer Unicode tables. Strip
    // these characters before checking for prohibited paths so the check catches aliases too. See
    // <https://developer.apple.com/library/archive/technotes/tn/tn1150.html#UnicodeSubtleties>.
    static IGNORABLE: OnceLock<Regex> = OnceLock::new();
    let ignorable = IGNORABLE
        .get_or_init(|| Regex::new(r"\p{Default_Ignorable_Code_Point}").expect("Unicode property"));
    Some(PathBuf::from(ignorable.replace_all(&text, "").as_ref()))
}

/// On macOS, applies case folding with a fixed locale followed by canonical decomposition. Handles
/// NFC/NFD, German ß, and Greek final sigma.
#[cfg(target_os = "macos")]
fn folded(text: &str) -> String {
    use objc2_foundation::{NSLocale, NSString, NSStringCompareOptions};
    let locale = NSLocale::localeWithLocaleIdentifier(&NSString::from_str("en_US_POSIX"));
    NSString::from_str(text)
        .stringByFoldingWithOptions_locale(
            NSStringCompareOptions::CaseInsensitiveSearch,
            Some(&locale),
        )
        .decomposedStringWithCanonicalMapping()
        .to_string()
}

/// Tests on other platforms use the original path text. The macOS app currently provides native
/// volume enumeration.
#[cfg(not(target_os = "macos"))]
fn folded(text: &str) -> String {
    text.to_owned()
}
