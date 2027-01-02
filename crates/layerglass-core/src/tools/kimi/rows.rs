//! The catalog determines where a setting row ends. Separate readers register standalone items such
//! as directories and hooks.
use super::texts;
use crate::catalog::settings::SettingsTable;
use crate::format::shape::{Others, Shape, fits};
use crate::model::declaration::{Reason, State};
use serde_json::Value;

/// Lists all declarations in this settings file. Descends into objects only when the catalog lists
/// further child keys. Keeps each list on one row.
pub(super) fn each<'a>(
    table: &SettingsTable,
    data: &'a Value,
    mut visit: impl FnMut(&[&'a str], &'a Value),
) {
    for (key, value) in data.as_object().into_iter().flatten() {
        walk(table, &mut vec![key], value, &mut visit);
    }
}

/// Looks up the original key segments because user-defined provider names can contain dots.
fn walk<'a>(
    table: &SettingsTable,
    path: &mut Vec<&'a str>,
    value: &'a Value,
    visit: &mut impl FnMut(&[&'a str], &'a Value),
) {
    if path.last() == Some(&"$schema") {
        return;
    }
    if let Some(map) = value.as_object().filter(|map| !map.is_empty())
        && table.has_keys_under(path)
    {
        for (key, v) in map {
            path.push(key);
            walk(table, path, v, visit);
            path.pop();
        }
    } else {
        visit(path, value);
    }
}

/// Skips known settings in the wrong file and retains declarations for unknown keys.
pub(super) fn status(table: &SettingsTable, path: &[&str]) -> (State, Reason) {
    if table.find(path).is_some() {
        (State::Selected, Reason::DeclaredHere)
    } else if [&*texts::SETTINGS, &*texts::TERMINAL, &*texts::REQUIREMENTS]
        .iter()
        .any(|other| other.find(path).is_some())
    {
        (State::Disabled, Reason::NotRead)
    } else {
        (State::Declared, Reason::LoadingNotChecked)
    }
}

/// An error may point to a field within an item or result from a missing required field in a parent
/// table.
pub(super) fn broken(
    path: &[&str],
    wrong: &[String],
    schema: &Shape,
    value: &Value,
) -> (State, Reason) {
    if path.iter().zip(wrong).all(|(key, bad)| *key == bad) || !matches_type(schema, path, value) {
        (State::Invalid, Reason::InvalidDeclaration)
    } else {
        (State::Disabled, Reason::InvalidSibling)
    }
}

/// Section validation reports only the first error. Checks each item's type separately to
/// distinguish other invalid items from those disabled by the first error.
fn matches_type(mut schema: &Shape, path: &[&str], value: &Value) -> bool {
    for key in path {
        schema = match schema {
            Shape::Map(inner) => inner,
            Shape::Object(fields, others) => match fields.iter().find(|field| field.name == *key) {
                Some(field) => &field.shape,
                None => match others {
                    Others::Shaped(inner) => inner,
                    Others::Ignored => return true,
                    Others::Refused => return false,
                },
            },
            _ => return true,
        };
    }
    fits(value, schema, &mut Vec::new())
}
