//! Reads front matter from skill files (`SKILL.md`), hook files (`HOOK.md`), and plugin commands.
//! Extracts the name and description along with any runtime requirements listed in
//! `metadata.openclaw`. When an unquoted colon in a description causes a standard YAML parse error,
//! OpenClaw retries that line as plain text.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/packages/markdown-core/src/frontmatter.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/shared/frontmatter.ts>
use super::merged::Node as Setting;
use crate::format::{
    json::{Json, LineIndex, Node},
    yaml,
};
use crate::model::declaration::HookRequirements;
use crate::sources::{Discovery, json::into_value};
use serde_json::{Map, Value};

const FENCE: &str = "---";

/// Fields that accept whole sentences. Reads them again as plain text on error.
const PROSE: [&str; 3] = ["description", "read_when", "summary"];

/// Values that mean off.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/utils/boolean.ts>
const OFF: [&str; 4] = ["false", "0", "no", "off"];

/// OpenClaw's section of `metadata`.
const OWN: &str = "openclaw";

/// Front matter for one file. All fields are empty if the file has no front matter.
#[derive(Default)]
pub(super) struct Header {
    /// The name and its line number.
    pub name: Option<(String, u32)>,
    pub description: Option<String>,
    /// The file specifies `user-invocable: false`, so users can't invoke it as a command.
    pub hidden: bool,
    /// Excludes the skill from the list visible to the model.
    pub manual_only: bool,
    /// The contents of `metadata.openclaw`.
    metadata: Map<String, Value>,
}

/// The result of reading one file.
pub(super) enum Reading {
    Read(Header),
    /// Malformed front matter and the line number of the error.
    Invalid(u32),
    /// The file can't be read or the front matter extends past the read limit, so the result is
    /// unknown.
    Unclear,
}

/// Whether the runtime requirements are met.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Condition {
    /// There are no requirements, or the configuration shows they're met.
    Met,
    /// Applies only to other operating systems.
    OtherSystem,
    SettingOff,
    /// Requires a program or environment variable that Layerglass doesn't check here.
    Runtime,
}

/// Reads front matter at the start of the file.
pub(super) fn read(scan: &mut Discovery<'_>, file: usize) -> Reading {
    let Some((raw, more)) = scan.opening(file) else {
        return Reading::Unclear;
    };
    let text = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
    let mut rows = text.split_inclusive('\n');
    let is_fence = |row: &str| row.trim_end() == FENCE;
    let Some(first) = rows
        .next()
        .filter(|row| is_fence(row) && row.ends_with('\n'))
    else {
        return Reading::Read(Header::default());
    };
    let start = first.len();
    let mut end = start;
    for row in rows {
        if is_fence(row) {
            return parse(text, start, end);
        }
        end += row.len();
    }
    if more {
        Reading::Unclear
    } else {
        Reading::Invalid(1)
    }
}

/// Parses the text between the two delimiters.
fn parse(text: &str, start: usize, end: usize) -> Reading {
    let block = &text[start..end];
    if block.trim().is_empty() {
        return Reading::Read(Header::default());
    }
    let parsed = yaml::parse(block, 0).or_else(|error| {
        let plain = quote_prose(block);
        if plain == block {
            return Err(error);
        }
        yaml::parse(&plain, 0).map_err(|_| error)
    });
    let index = LineIndex::new(block);
    // Line numbers start at 1. Account for the opening delimiter as well.
    match parsed {
        Ok(node) if node.members().is_some() => Reading::Read(header(&node, block)),
        Ok(_) => Reading::Invalid(2),
        Err(error) => Reading::Invalid(index.line(error.at) + 1),
    }
}

/// Quotes the entire value on each line of prose. Leaves quoted values and block scalars alone and
/// preserves line numbers.
fn quote_prose(block: &str) -> String {
    block
        .split_inclusive('\n')
        .map(|row| {
            let line = row.trim_end_matches(['\n', '\r']);
            let Some((key, value)) = line.split_once(':') else {
                return row.to_owned();
            };
            let value = value.trim();
            let block_style = value.starts_with(['|', '>']);
            if !PROSE.contains(&key) || value.is_empty() || block_style {
                return row.to_owned();
            }
            let bare = ['"', '\'']
                .iter()
                .find_map(|quote| value.strip_prefix(*quote)?.strip_suffix(*quote))
                .unwrap_or(value);
            let quoted = Value::String(bare.to_owned());
            format!("{key}: {quoted}{}", &row[line.len()..])
        })
        .collect()
}

/// Extracts the fields Layerglass uses.
fn header(node: &Node, block: &str) -> Header {
    let text = |key: &str| {
        let value = match &node.get(key)?.value {
            Json::String(text) | Json::Number(text) => text.trim().to_owned(),
            Json::Bool(on) => on.to_string(),
            _ => return None,
        };
        (!value.is_empty()).then_some(value)
    };
    let line = |key: &str| {
        // Adding quotes preserves line numbers, so look up the line containing the key.
        let row = block
            .lines()
            .position(|row| row.split_once(':').is_some_and(|(name, _)| name == key));
        row.map_or(1, |n| n as u32 + 2)
    };
    let metadata = match node.get("metadata").map(|node| (&node.value, plain(node))) {
        // Parse a string as JSON5.
        Some((Json::String(text), _)) => {
            crate::format::json::parse_as(crate::model::Lang::Json5, text)
                .map(|root| into_value(&root))
                .unwrap_or_default()
        }
        Some((_, value)) => value,
        None => Value::Null,
    };
    let metadata = match metadata {
        Value::Object(mut members) => match members.remove(OWN) {
            Some(Value::Object(own)) => own,
            _ => Map::new(),
        },
        _ => Map::new(),
    };
    Header {
        name: text("name").map(|name| (name, line("name"))),
        description: text("description"),
        hidden: text("user-invocable")
            .is_some_and(|text| OFF.contains(&text.to_lowercase().as_str())),
        manual_only: text("disable-model-invocation").is_some_and(|text| {
            matches!(text.to_lowercase().as_str(), "true" | "1" | "yes" | "on")
        }),
        metadata,
    }
}

/// Strips location information and returns a plain JSON value.
fn plain(node: &Node) -> Value {
    match &node.value {
        Json::Null => Value::Null,
        Json::Bool(on) => Value::Bool(*on),
        Json::Number(text) => serde_json::from_str(text).unwrap_or(Value::Null),
        Json::String(text) => Value::String(text.clone()),
        Json::Array(items) => Value::Array(items.iter().map(plain).collect()),
        Json::Object(members) => Value::Object(
            members
                .iter()
                .map(|member| (member.name.clone(), plain(&member.value)))
                .collect(),
        ),
    }
}

impl Header {
    /// A string from `metadata.openclaw`.
    pub(super) fn text(&self, key: &str) -> Option<&str> {
        self.metadata
            .get(key)?
            .as_str()
            .filter(|text| !text.is_empty())
    }

    /// A set of names from `metadata.openclaw`.
    pub(super) fn names(&self, key: &str) -> Vec<&str> {
        names(self.metadata.get(key))
    }

    /// Returns only names declared by the hook. Variable values in the configuration aren't runtime
    /// requirements.
    pub(super) fn hook_requirements(&self) -> Option<HookRequirements> {
        let requires = self.metadata.get("requires")?.as_object()?;
        let list = |key: &str| {
            names(requires.get(key))
                .into_iter()
                .map(crate::redact::mask)
                .collect()
        };
        let requirements = HookRequirements {
            bins: list("bins"),
            any_bins: list("anyBins"),
            env: list("env"),
        };
        (requirements != HookRequirements::default()).then_some(requirements)
    }

    /// Checks whether the runtime requirements are met. `root` is the merged configuration. `entry`
    /// holds this item's settings and can supply environment variables.
    /// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/shared/config-eval.ts>
    pub(super) fn condition(
        &self,
        root: &Setting,
        entry: Option<&Setting>,
        defaults: &[&str],
    ) -> Condition {
        let systems = self.names("os");
        if !systems.is_empty() && !systems.iter().any(|name| is_this_system(name)) {
            return Condition::OtherSystem;
        }
        let requires = self.metadata.get("requires").and_then(Value::as_object);
        let Some(requires) = requires else {
            return Condition::Met;
        };
        if self.metadata.get("always") == Some(&Value::Bool(true)) {
            return Condition::Met;
        }
        let list = |key: &str| names(requires.get(key));
        if list("config")
            .iter()
            .any(|path| !is_on(root, path, defaults))
        {
            return Condition::SettingOff;
        }
        let provided = |name: &&str| {
            let own = entry.and_then(|entry| entry.at(&["env", name])?.text());
            let key = entry.and_then(|entry| entry.get("apiKey"));
            own.is_some_and(|value| !value.trim().is_empty())
                || key.is_some() && self.text("primaryEnv") == Some(name)
        };
        if list("bins").is_empty() && list("anyBins").is_empty() && list("env").iter().all(provided)
        {
            Condition::Met
        } else {
            Condition::Runtime
        }
    }
}

/// Accepts names as a list or a comma-separated string.
fn names(value: Option<&Value>) -> Vec<&str> {
    let parts: Vec<&str> = match value {
        Some(Value::String(text)) => text.split(',').collect(),
        Some(Value::Array(items)) => items.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    parts
        .into_iter()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect()
}

/// Checks whether the name matches the current operating system.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/shared/requirements.ts>
fn is_this_system(name: &str) -> bool {
    let known: &[&str] = if cfg!(target_os = "macos") {
        &["darwin", "macos"]
    } else if cfg!(windows) {
        &["win32"]
    } else {
        &["linux"]
    };
    known.contains(&name.to_lowercase().as_str())
}

/// Checks whether a setting identified by a dotted path is on. Skills and hooks specify their own
/// defaults.
fn is_on(root: &Setting, path: &str, defaults: &[&str]) -> bool {
    let keys: Vec<&str> = path.split('.').filter(|key| !key.is_empty()).collect();
    match root.at(&keys) {
        Some(node) => match node.plain() {
            Some(Value::Null) => false,
            Some(Value::Bool(on)) => *on,
            Some(Value::String(text)) => !text.trim().is_empty(),
            Some(Value::Number(number)) => number.as_f64() != Some(0.0),
            _ => true,
        },
        None => defaults.contains(&path),
    }
}
