//! A skill or its legacy command form (see <https://code.claude.com/docs/en/skills>). Codex skills
//! and custom prompts also use this type.
//!
//! `tools/claude/skills/` and `tools/codex/skills/` populate it and store it in the item's
//! `detail`. See `model/mod.rs` for the attributes on this type.

use serde::Serialize;

use super::{Field, Folder, Use};

/// A skill or command. Skills use `name` or fall back to the folder name. Commands use their path
/// or manifest key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Skill {
    /// Declarations the tool can't use stay in the list. Health and Sharing use this determination.
    pub diagnostic: Option<super::DefinitionDiagnostic>,
    /// The `description` field. If it's missing for Claude Code, the first line of the body serves
    /// as the description, matching Claude Code's documented behavior.
    pub description: Option<String>,
    /// What to type to invoke it, including argument hints. Examples include `/figma:figma-use` and
    /// `/deploy [env]`, or `$deploy` and `/prompts:draftpr` for Codex.
    pub command: String,
    pub fields: Vec<Field>,
    /// Codex custom prompts are manual only, as are Codex skills with
    /// `policy.allow_implicit_invocation` set to false in `agents/openai.yaml`. Claude Code uses
    /// `disable-model-invocation` in front matter and accepts `true`, `yes`, `on`, or `1`. See
    /// "Control who invokes a skill" in the skills documentation.
    pub manual_only: bool,
    /// Claude Code's `user-invocable` is false, so the user can't invoke this skill directly.
    pub claude_only: bool,
    /// The skill directory, or `None` for commands.
    pub folder: Option<Folder>,
    /// The value in `skillOverrides`, such as `off`. Disabled Codex skills also use `off`. This is
    /// `None` if no setting mentions the skill.
    pub visibility: Option<String>,
    pub uses: Vec<Use>,
    /// The ID of the skill with the same name that runs in its place.
    pub replaced_by: Option<String>,
    /// The administrator's `strictPluginOnlyCustomization` policy blocks loading skills from this
    /// source.
    pub blocked_by_policy: bool,
}

/// Who can invoke the declared skill. Both forms of invocation can be disabled even when the
/// declaration loads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum SkillAccess {
    /// The skill can't load. The original declaration and its diagnostic are retained.
    Unavailable,
    /// The skill can load, but both forms of invocation are restricted.
    Neither,
    /// The skill requires manual invocation by the user.
    Manual,
    /// Only the model can invoke the skill.
    Automatic,
    /// Both the user and the model can invoke the skill.
    Both,
}

/// Invocation methods allowed by the declaration. Methods the official documentation doesn't
/// address are left blank. The switches list the fields that actually take effect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Invocation {
    pub manual: Option<bool>,
    pub command: Option<String>,
    pub automatic: Option<bool>,
    pub fields: Vec<String>,
}
