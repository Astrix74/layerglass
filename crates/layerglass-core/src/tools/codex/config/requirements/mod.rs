//! Checks whether Codex can use the managed requirements. Validates the structure of each source
//! read and checks that the managed script directory is available. `config/merge` merges
//! requirements and applies enforced values.

/// Managed hook types and the directory for the current platform.
mod hooks;
/// The structure of MCP and plugin MCP allow lists.
mod mcp;
/// Requirement fields the current readers use and their types.
mod schema;

use super::layers::Layer;
use crate::reading::Builder;

/// Determines whether any requirements remain unresolved by checking each original layer separately
/// so a higher-priority source can't hide an invalid file.
pub(super) fn unknown(layers: &[Layer], b: &mut Builder) -> bool {
    let readable = layers.iter().all(|layer| {
        layer
            .opened
            .as_ref()
            .and_then(|opened| opened.json())
            .is_some_and(|read| schema::valid(read.node))
    });
    !readable || !hooks::directories_valid(layers, b)
}
