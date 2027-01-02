//! Reads Markdown front matter fields already parsed and masked during the scan. Names,
//! descriptions, lists, and full details share one value tree. Each value retains its original
//! location and the same secret ID. Markdown rules still determine the first line of the body.

use crate::format::markdown;
use crate::model::{Field, Shape};
use crate::reading::Builder;

/// All fields in a Markdown file and the first line of its body.
pub(crate) struct Header {
    /// All parsed fields, with their text masked.
    fields: Vec<Field>,
    /// Hints such as `argument-hint` use the decoded string or the first source line of a nonstring
    /// value, with secrets masked.
    written: Vec<(String, String)>,
    /// The first nonempty line of the body, trimmed and masked.
    pub first_line: Option<String>,
}

/// Reads front matter from a registered file. Missing files and malformed front matter yield no
/// structured fields. The full file view can still show errors.
pub(crate) fn read(b: &Builder, file: &str) -> Header {
    let opened = b.open(file);
    let parsed = opened.as_ref().and_then(|opened| opened.json());
    let fields = parsed
        .as_ref()
        .map(|read| read.fields(read.node, &[]))
        .unwrap_or_default();
    let written = parsed
        .as_ref()
        .and_then(|read| {
            read.node.members().map(|members| {
                crate::format::json::last_members(members)
                    .into_iter()
                    .map(|member| {
                        let text = match &member.value.value {
                            crate::format::json::Json::String(_) => {
                                read.text(Some(&member.value)).unwrap_or_default()
                            }
                            _ => read
                                .mask
                                .raw(&member.value)
                                .lines()
                                .next()
                                .unwrap_or_default()
                                .trim()
                                .to_owned(),
                        };
                        (read.mask.name(member), text)
                    })
                    .collect()
            })
        })
        .unwrap_or_default();
    let masked = b
        .loaded(file)
        .map(|loaded| loaded.masked_text())
        .unwrap_or_default();
    Header {
        fields,
        written,
        first_line: markdown::first_line(&masked).map(str::to_owned),
    }
}

impl Header {
    /// Returns a scalar field's text, or `None` if the field is missing, empty, null, or a
    /// container.
    pub(crate) fn text(&self, key: &str) -> Option<String> {
        let value = &self.fields.iter().find(|field| field.name == key)?.value;
        let absent =
            value.text.is_empty() || (value.shape == Shape::Literal && value.text == "null");
        (!matches!(value.shape, Shape::List | Shape::Map) && !absent).then(|| value.text.clone())
    }

    /// Splits a scalar according to the comma rules or reads the direct string children of a list.
    /// Nested containers remain in the full field details.
    pub(crate) fn list(&self, key: &str) -> Vec<String> {
        let Some(field) = self.fields.iter().find(|field| field.name == key) else {
            return Vec::new();
        };
        let value = &field.value;
        match value.shape {
            Shape::String => markdown::split_list(&value.text),
            Shape::List => value
                .entries
                .iter()
                .filter(|entry| entry.depth == 0 && entry.shape == Shape::String)
                .map(|entry| entry.text.clone())
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Returns the hint text for a field. List forms of `argument-hint` keep their brackets, and
    /// strings use the decoded text.
    pub(crate) fn written(&self, key: &str) -> Option<String> {
        self.written
            .iter()
            .find(|(name, value)| name == key && !value.is_empty())
            .map(|(_, value)| value.clone())
    }

    /// Lists full fields for the detail column, skipping names already shown elsewhere.
    pub(crate) fn fields(&self, skip: &[&str]) -> Vec<Field> {
        self.fields
            .iter()
            .filter(|field| !skip.contains(&field.name.as_str()))
            .cloned()
            .collect()
    }
}
