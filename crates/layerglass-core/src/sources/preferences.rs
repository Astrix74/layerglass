//! The two configuration keys Codex stores in system preferences and a replaceable read-only
//! interface. Scans take an explicit reader. Tests use an in-memory implementation and ordinary
//! `scan` uses an empty one. Only the macOS app's production entry point selects the system reader.

/// Preference keys defined in the official Codex managed configuration documentation. Callers can't
/// supply arbitrary domains or keys. See
/// <https://learn.chatgpt.com/docs/enterprise/managed-configuration>.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PreferenceKey {
    /// The default `config.toml` encoded in Base64.
    CodexConfig,
    /// The administrator's `requirements.toml` encoded in Base64.
    CodexRequirements,
}

impl PreferenceKey {
    /// The system preference domain for both fixed keys.
    pub fn domain(self) -> &'static str {
        "com.openai.codex"
    }

    /// The exact key name from the official documentation, also used in the report.
    pub fn key(self) -> &'static str {
        match self {
            Self::CodexConfig => "config_toml_base64",
            Self::CodexRequirements => "requirements_toml_base64",
        }
    }
}

/// An existing preference value. The original text lives only for this read. The report retains the
/// masked decoded content and whether the value is forced.
pub struct PreferenceValue {
    /// The string read from preferences. A type mismatch or failure to convert within the read
    /// limit yields `None`. In either case, the source is still registered as unreadable.
    pub value: Option<String>,
    /// Whether the system marks this key as forced. Configuration rules determine where it applies.
    pub forced: bool,
}

/// Reads the fixed Codex preference keys. Returns `None` for a missing key and a `PreferenceValue`
/// even when an existing value can't be read.
pub trait Preferences: Send + Sync {
    /// Retrieves the value of `key` and whether it's forced. The system reader uses the value
    /// already supplied by the system and releases the original after this read.
    fn read(&self, key: PreferenceKey) -> Option<PreferenceValue>;
}

/// An empty system preference source for ordinary core scans and tests in temporary directories.
pub struct NoPreferences;

impl Preferences for NoPreferences {
    /// Returns no preferences in temporary environments and ordinary core scans.
    fn read(&self, _key: PreferenceKey) -> Option<PreferenceValue> {
        None
    }
}

/// Reads system preferences for the current macOS user. The app's normal entry point injects this
/// reader explicitly.
pub struct SystemPreferences;

impl Preferences for SystemPreferences {
    /// Passes a fixed key to the current platform's read-only adapter.
    fn read(&self, key: PreferenceKey) -> Option<PreferenceValue> {
        system_value(key)
    }
}

/// Maximum byte length of the Base64 encoding. Decoded TOML still uses the ordinary file size
/// limit.
pub(crate) const MAX_ENCODED_BYTES: usize =
    (crate::fs::read_scope::MAX_FILE_BYTES as usize).div_ceil(3) * 4;

/// Queries the preference value already provided by the system and whether it's forced. See Apple's
/// CFPreferences documentation at
/// <https://developer.apple.com/documentation/corefoundation/cfpreferencescopyappvalue(_:_:)>.
#[cfg(target_os = "macos")]
fn system_value(key: PreferenceKey) -> Option<PreferenceValue> {
    use objc2_core_foundation::{
        CFPreferencesAppValueIsForced, CFPreferencesCopyAppValue, CFString,
    };

    let domain = CFString::from_str(key.domain());
    let name = CFString::from_str(key.key());
    let read = CFPreferencesCopyAppValue(&name, &domain)?;
    let forced = CFPreferencesAppValueIsForced(&name, &domain);
    // Base64 uses only ASCII. Check the UTF-16 length first to avoid allocating a full Rust string
    // for an oversized system value.
    let value = read
        .downcast_ref::<CFString>()
        .filter(|text| text.length() <= MAX_ENCODED_BYTES as isize)
        .map(ToString::to_string);
    Some(PreferenceValue { value, forced })
}

/// Other platforms lack the macOS preference domain and report the value as missing.
#[cfg(not(target_os = "macos"))]
fn system_value(_key: PreferenceKey) -> Option<PreferenceValue> {
    None
}
