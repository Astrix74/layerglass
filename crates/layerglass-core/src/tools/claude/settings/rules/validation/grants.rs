//! Revokes grants alongside malformed restrictions in the same managed source so an invalid deny
//! rule can't leave an allow rule in effect. See
//! <https://code.claude.com/docs/en/managed-settings#keys-that-fail-closed> and
//! invalid-values-inside-sandbox.

use super::{Rejections, SettingExclusion, Value, entries};
use crate::format::json::{Json, Node};

/// Uses the original text of the current object to decide whether to withhold grants. A null value
/// removes a key and has the same effect as omitting it.
pub(super) fn withhold<'a>(value: &mut Value<'a>, path: &[&str], rejected: &mut Rejections<'a>) {
    let (restrictions, grants, any_invalid): (&[&str], &[&str], bool) = match path {
        ["permissions"] => (&["deny", "ask"], &["allow", "additionalDirectories"], false),
        ["autoMode"] => (&["soft_deny", "hard_deny"], &["allow", "environment"], true),
        ["sandbox", "network"] => (&["deniedDomains"], &["allowedDomains"], true),
        ["sandbox", "filesystem"] => (
            &["denyRead", "denyWrite"],
            &["allowRead", "allowWrite"],
            true,
        ),
        _ => return,
    };
    if restrictions
        .iter()
        .any(|name| invalid_list(value.node.get(name), any_invalid))
    {
        for grant in grants {
            if let Some(held) = value.get(grant) {
                rejected.insert(
                    (held.document.file, held.node.start),
                    SettingExclusion::InvalidRestriction,
                );
                value.remove(&[grant]);
            }
        }
    }
}

/// Missing and null values are allowed. Other non-list values are invalid. When entries are
/// checked, even one non-string entry revokes grants in the same group.
fn invalid_list(node: Option<&Node>, any_invalid: bool) -> bool {
    match node.map(|node| &node.value) {
        None | Some(Json::Null) => false,
        Some(Json::Array(items)) => {
            any_invalid && items.iter().any(|item| !entries::plain_text(item))
        }
        Some(_) => true,
    }
}
