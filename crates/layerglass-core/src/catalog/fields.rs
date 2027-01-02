//! Looks up field descriptions by item type and lists hook events in documentation order.
use crate::model::{Bilingual, FieldOwner, HookEvent};
use serde::Deserialize;
use std::collections::HashMap;

/// A one-line description of a field or event.
#[derive(Deserialize)]
pub(crate) struct Row {
    pub field: String,
    #[serde(rename = "source")]
    _source: String,
    #[serde(flatten)]
    pub sentence: Bilingual,
}

/// Preserves event order separately. All other list names must be known item types.
#[derive(Deserialize)]
struct File {
    #[serde(rename = "checked")]
    _checked: String,
    #[serde(default, rename = "hookEvent")]
    events: Vec<Row>,
    #[serde(flatten)]
    rows: HashMap<FieldOwner, Vec<Row>>,
}

/// Field descriptions and hook events for one tool.
#[derive(Default)]
pub(crate) struct FieldTable {
    pub rows: HashMap<FieldOwner, Vec<Row>>,
    pub events: Vec<HookEvent>,
}

impl FieldTable {
    /// Fails to parse the entire table if any list name is unknown or a description is missing.
    pub(crate) fn read(text: &str) -> Option<Self> {
        let file: File = serde_json::from_str(text).ok()?;
        let events = file
            .events
            .into_iter()
            .map(|row| HookEvent {
                name: row.field,
                sentence: Some(row.sentence),
            })
            .collect();
        Some(Self {
            rows: file.rows,
            events,
        })
    }
}
