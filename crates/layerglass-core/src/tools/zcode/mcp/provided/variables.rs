//! Plugin servers can use `${…}` variables for plugin and project directories, options the user
//! supplies, and environment variables. ZCode disables the server if an option or environment
//! variable is missing.
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/plugins/mcp.ts>
use super::super::super::plugins::Plugin;
use serde_json::Value;

/// Variables whose values ZCode supplies.
const GIVEN: [&str; 6] = [
    "CLAUDE_PLUGIN_ROOT",
    "ZCODE_PLUGIN_ROOT",
    "CLAUDE_PLUGIN_DATA",
    "ZCODE_PLUGIN_DATA",
    "CLAUDE_PROJECT_DIR",
    "ZCODE_PROJECT_DIR",
];

/// Variables available only in sessions and skills. Using them in a server declaration always
/// fails.
const ELSEWHERE: [&str; 5] = [
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_SESSION_ID",
    "ZCODE_SESSION_ID",
    "CLAUDE_SKILL_DIR",
    "ZCODE_SKILL_DIR",
];

/// Reasons a variable lacks a known value, in increasing order of certainty.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Missing {
    /// We can't tell here whether an environment variable or encrypted option has a value.
    Unknown,
    /// An option the user hasn't filled in.
    Option,
}

/// The options available to a plugin.
pub(super) struct Variables<'a> {
    declared: Option<&'a Value>,
    written: &'a Value,
}

impl<'a> Variables<'a> {
    /// Collects the options a plugin declares and the values the user supplies.
    pub(super) fn new(plugin: &'a Plugin) -> Self {
        Self {
            declared: plugin.manifest.data.get("userConfig"),
            written: &plugin.options,
        }
    }

    /// Checks the text for variables without known values. Returns an error for a variable that
    /// isn't allowed here. `private` means the text can contain private values.
    pub(super) fn missing(&self, text: &str, private: bool) -> Result<Option<Missing>, ()> {
        let mut missing = None;
        for part in text.split("${").skip(1) {
            let Some((name, _)) = part.split_once('}').filter(|(name, _)| !name.is_empty()) else {
                continue;
            };
            missing = missing.max(self.look(name, private)?);
        }
        Ok(missing)
    }

    /// Looks up one variable.
    fn look(&self, name: &str, private: bool) -> Result<Option<Missing>, ()> {
        if GIVEN.contains(&name) {
            return Ok(None);
        }
        if ELSEWHERE.contains(&name) {
            return Err(());
        }
        if let Some(key) = name.strip_prefix("user_config.") {
            let option = self.declared.and_then(|declared| declared.get(key));
            let field = |key: &str| option.and_then(|option| option.get(key));
            let secret = field("sensitive") == Some(&Value::Bool(true));
            if secret && !private {
                return Err(());
            }
            let known = self.written.get(key).or(field("default")).is_some();
            return Ok(match (known, secret) {
                (true, _) => None,
                (false, true) => Some(Missing::Unknown),
                (false, false) => Some(Missing::Option),
            });
        }
        let plain = name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
            && !name.as_bytes()[0].is_ascii_digit();
        let environment = name.starts_with("ZCODE_") || private && plain;
        // Leave other forms as written. They aren't variables.
        Ok(environment.then_some(Missing::Unknown))
    }
}
