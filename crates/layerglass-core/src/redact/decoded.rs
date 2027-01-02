//! Finds additional secrets visible only after decoding TOML or YAML. Ordinary matches retain exact
//! source spans. Values whose source differs because of escaping or line folding are masked in
//! full. All ranges still come from the parse tree, so the same indices work in reports, file
//! views, searches, and when revealing secrets.

use std::ops::Range;

use crate::format::json::{Json, Node};

/// Checks strings and object keys. Adds a range for the entire value only if decoding reveals a
/// secret and the decoded form differs from the source. `text` is the original file text shown to
/// the user, `node` supplies matching offsets, and `out` collects ranges to merge.
pub(super) fn find(text: &str, node: &Node, out: &mut Vec<Range<usize>>) {
    match &node.value {
        Json::String(value) => {
            let range = node.string_range();
            if text.get(range.clone()) != Some(value) && !super::find(value).is_empty() {
                out.push(range);
            }
        }
        Json::Array(items) => {
            for item in items {
                find(text, item, out);
            }
        }
        Json::Object(members) => {
            for member in members {
                if !super::find(&member.name).is_empty() {
                    out.push(member.name_at.clone());
                }
                find(text, &member.value, out);
            }
        }
        _ => {}
    }
}
