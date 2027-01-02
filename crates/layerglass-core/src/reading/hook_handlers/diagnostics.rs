//! Required hook handler fields documented in the two tools' official Hooks references.

use crate::format::json::Node;
use crate::model::{DefinitionDiagnostic, Written};
use crate::reading::JsonFile;

/// Records missing fields, unknown types, and types the tool explicitly skips. The caller supplies
/// stable IDs for array positions.
pub(super) fn definition(
    key: String,
    read: &JsonFile,
    handler: &Node,
    origin: &super::Origin,
) -> Option<DefinitionDiagnostic> {
    let ty = handler.get("type");
    let written = Some(Written {
        file: read.file.to_owned(),
        lines: read.lines_of_node(ty.unwrap_or(handler)),
    });
    let Some(ty) = ty.and_then(Node::as_str).filter(|s| !s.trim().is_empty()) else {
        return DefinitionDiagnostic::required(key, vec!["type".to_owned()], written);
    };
    let fields = match (origin.fields)(ty) {
        Ok(fields) => fields,
        Err(reason) => return Some(DefinitionDiagnostic::new(key, reason, written)),
    };
    let missing: Vec<_> = fields
        .iter()
        .copied()
        .filter(|field| {
            handler
                .get(field)
                .and_then(Node::as_str)
                .is_none_or(|s| s.trim().is_empty())
        })
        .map(str::to_owned)
        .collect();
    // Open the whole handler for a missing field. A field of the wrong type has its own location.
    let lines = missing
        .iter()
        .find_map(|name| handler.get(name))
        .map(|node| read.lines_of_node(node));
    DefinitionDiagnostic::required(
        key,
        missing,
        lines.map(|lines| Written {
            file: read.file.to_owned(),
            lines,
        }),
    )
}
