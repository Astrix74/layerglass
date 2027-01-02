//! The actual source of configuration content in a report. The interface distinguishes original
//! files on disk, parsed plists, and system preferences so it can explain which text the line
//! numbers refer to.

use serde::Serialize;

/// Where the configuration content came from. `FileMeta.path` holds the display path for file
/// sources.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum FileOrigin {
    /// A regular file on disk. Positions refer to the original text.
    Disk,
    /// An XML or binary plist shown as deterministic JSON. Positions refer to the parsed
    /// configuration.
    Plist,
    /// A specific system preference key whose contents are Base64-decoded TOML.
    Preference {
        domain: String,
        /// The key name the system actually uses.
        key: String,
        forced: bool,
    },
}
