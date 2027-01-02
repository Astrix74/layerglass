//! Property order in `enabledPlugins` affects which hook wins when names match. In Claude Code
//! 2.1.323, `XBo` merges layers from lowest to highest, and `PAo` and `R1e` preserve
//! `Object.entries` order. A repeated property keeps its first insertion position and takes its
//! last value.

use super::Value;
use crate::format::json::{self, Member};

/// Orders properties in the original plugin object by first occurrence. Each property still points
/// to the value and line number of its last occurrence.
pub(super) fn members(members: &[Member]) -> Vec<&Member> {
    let mut unique = json::last_members(members);
    unique.sort_by_key(|member| members.iter().position(|first| first.name == member.name));
    unique
}

/// Restores the lower layer's insertion order in the merged object. Preserves overriding values and
/// their sources from the higher layer and appends new properties in that layer's order.
pub(super) fn merge(higher: &mut Value, lower: &Value) {
    higher.members.sort_by_key(|member| {
        lower
            .members
            .iter()
            .position(|first| first.written.name == member.written.name)
            .unwrap_or(lower.members.len())
    });
}
