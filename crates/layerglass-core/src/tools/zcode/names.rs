//! Checks required fields. Skill and subagent names come from front matter, but skills without it
//! use their directory name. Command names come from paths. The rules follow
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/skills/index.ts>
//! for skills,
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/commands/index.ts>
//! for commands, and
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/shared/src/subagent-profile-parser.ts>
//! for subagents.
use super::extensions::Entry;
use super::header::{self, Front};
use crate::model::declaration::Category;
use crate::sources::{Discovery, declarations::described};

/// The result of reading the front matter.
pub(super) enum Reading {
    /// A valid entry with its name and the line that declares it.
    Named(String, Option<u32>),
    /// ZCode doesn't load this file.
    Invalid,
    /// The portion read isn't enough to decide.
    Unclear,
}

/// Checks the required fields and returns the name for this kind of entry.
pub(super) fn read(scan: &mut Discovery<'_>, entry: &Entry, kind: Category) -> Reading {
    let Some((text, more)) = scan.opening(entry.file) else {
        return Reading::Unclear;
    };
    let front = header::split(&text, more);
    scan.catalog.files[entry.file].description = description(&front, kind);
    match kind {
        Category::Skills => match front {
            Front::Unfinished => Reading::Unclear,
            // A skill without front matter uses its directory name and needs no description.
            Front::Missing { .. } => match &entry.id {
                Some(id) => Reading::Named(id.clone(), None),
                None => Reading::Unclear,
            },
            Front::Present { header, .. } => {
                let filled = |key| header.field(key, true).filter(|(text, _)| !text.is_empty());
                match (filled("name"), filled("description")) {
                    (Some((name, line)), Some(_)) => Reading::Named(name, Some(line)),
                    _ => Reading::Invalid,
                }
            }
        },
        Category::Commands => {
            let Some(id) = entry.id.clone().filter(|id| command_name(id)) else {
                return Reading::Invalid;
            };
            // An omitted description falls back to the first body line with text. Empty quotes
            // prevent that fallback.
            let described = match &front {
                Front::Unfinished => return Reading::Unclear,
                Front::Missing { body } => header::first_text(body).is_some() || more,
                Front::Present { header, body } => match header.field("description", false) {
                    Some((text, _)) => !text.is_empty(),
                    None => header::first_text(body).is_some() || more,
                },
            };
            if described {
                Reading::Named(id, None)
            } else {
                Reading::Invalid
            }
        }
        _ => match front {
            Front::Unfinished => Reading::Unclear,
            Front::Missing { .. } => Reading::Invalid,
            Front::Present { header, .. } => {
                match (
                    header.profile_text("name"),
                    header.profile_text("description"),
                ) {
                    (Some((name, line)), Some(_)) if header.profile_servers_valid() => {
                        Reading::Named(name, Some(line))
                    }
                    _ => Reading::Invalid,
                }
            }
        },
    }
}

/// Shows the front matter `description` in the list. Commands fall back to the first body line with
/// text if the field is missing.
pub(super) fn description(front: &Front<'_>, kind: Category) -> Option<String> {
    let text = match (front, kind) {
        (Front::Present { header, body }, Category::Commands) => header
            .field("description", false)
            .map(|(text, _)| text)
            .or_else(|| header::first_text(body).map(str::to_owned)),
        (Front::Missing { body }, Category::Commands) => {
            header::first_text(body).map(str::to_owned)
        }
        (Front::Present { header, .. }, Category::Skills) => {
            header.field("description", true).map(|(text, _)| text)
        }
        (Front::Present { header, .. }, _) => {
            header.profile_text("description").map(|(text, _)| text)
        }
        _ => None,
    };
    text.and_then(|text| described(&text))
}

/// Command names allow up to 64 lowercase letters, digits, underscores, colons, and hyphens. They
/// must start with a letter or digit.
pub(super) fn command_name(name: &str) -> bool {
    let letter = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    name.len() <= 64
        && name.bytes().next().is_some_and(letter)
        && name.bytes().all(|c| letter(c) || b"_:-".contains(&c))
}
