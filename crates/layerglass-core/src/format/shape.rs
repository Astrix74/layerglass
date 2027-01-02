//! Describes the allowed shapes of JSON values, locates mismatches, and explains what's expected
//! there. Each tool keeps its field table in its own directory and uses [`fits`] to check one value
//! or [`mismatches`] to list problems throughout the configuration.
use crate::model::Expected;
use serde_json::Value;

#[cfg(test)]
#[path = "../../tests/unit/format/shape.rs"]
mod tests;

/// An allowed shape for a value.
#[derive(Clone, Copy)]
pub(crate) enum Shape {
    Switch,
    Positive,
    PositiveWhole,
    /// An integer greater than or equal to zero.
    Count,
    /// An integer within an inclusive range.
    Whole(i64, i64),
    /// An integer within an inclusive range. Rejects decimal notation such as `1.0`.
    Integer(i64, i64),
    /// A number within an inclusive range.
    Between(f64, f64),
    /// Any text, including an empty string.
    Text,
    /// Text with at least one character.
    Filled,
    /// Text whose length in UTF-16 code units falls within an inclusive range.
    Utf16Length(usize, usize),
    /// Checks the length in UTF-16 code units after trimming surrounding whitespace.
    TrimmedUtf16Length(usize, usize),
    /// A complete address with an explicit scheme.
    Address,
    Word(&'static [&'static str]),
    /// Text, a number, or a boolean.
    Scalar,
    /// `true` or nonempty text.
    ShellChoice,
    /// A list whose items all have the same shape. The number specifies the minimum item count.
    List(&'static Shape, usize),
    /// A list whose items all have the same shape, with lower and upper bounds on the item count.
    BoundedList(&'static Shape, usize, usize),
    /// An object with arbitrary keys whose values all have the same shape.
    Map(&'static Shape),
    Object(&'static [Field], Others),
    /// An object in which one field's value determines the shape of the remaining fields.
    Tagged(&'static str, &'static [(&'static str, Shape)]),
    /// The given shape or `null`.
    Nullable(&'static Shape),
    /// Any one of several shapes.
    OneOf(&'static [Shape]),
    Any,
}

/// How to handle keys outside the predefined fields.
#[derive(Clone, Copy)]
pub(crate) enum Others {
    /// Ignores the key.
    Ignored,
    /// Treats the key as an error.
    Refused,
    /// Requires the value to match the given shape.
    Shaped(&'static Shape),
}

/// A field in an object.
#[derive(Clone, Copy)]
pub(crate) struct Field {
    pub name: &'static str,
    pub shape: Shape,
    required: bool,
}

/// An optional field.
pub(crate) const fn field(name: &'static str, shape: Shape) -> Field {
    Field {
        name,
        shape,
        required: false,
    }
}

/// A required field.
pub(crate) const fn required(name: &'static str, shape: Shape) -> Field {
    Field {
        name,
        shape,
        required: true,
    }
}

/// Whether all content at a path was read. When several files make up a configuration, one may be
/// unreadable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Extent {
    /// All content was read.
    Whole,
    /// The object or list may have additional members.
    Open,
    /// Unread content may merge with the value or replace it entirely.
    Replaceable,
}

/// Checks whether the value matches the shape. On failure, `path` points to the error.
pub(crate) fn fits(value: &Value, shape: &Shape, path: &mut Vec<String>) -> bool {
    Check { extent: None }.fits(value, shape, path)
}

/// Determines from a path whether all content there was read.
pub(crate) type ExtentAt<'a> = &'a dyn Fn(&[String]) -> Extent;

/// Conditions for checking a value.
#[derive(Clone, Copy)]
struct Check<'a> {
    /// Absent when all content was read.
    extent: Option<ExtentAt<'a>>,
}

impl Check<'_> {
    /// Checks whether all content at this path was read.
    fn extent(&self, path: &[String]) -> Extent {
        self.extent.map_or(Extent::Whole, |extent| extent(path))
    }

    /// Checks whether any shape matches. If none matches, leaves the path at the deepest match
    /// because the other shapes are less likely to be what the user intended.
    fn any<'s>(
        &self,
        value: &Value,
        shapes: impl Iterator<Item = &'s Shape>,
        path: &mut Vec<String>,
    ) -> bool {
        let start = path.len();
        let mut deepest = Vec::new();
        for shape in shapes {
            if self.fits(value, shape, path) {
                path.truncate(start);
                return true;
            }
            let tail = path.split_off(start);
            if tail.len() > deepest.len() {
                deepest = tail;
            }
        }
        path.append(&mut deepest);
        false
    }

    /// Checks whether the value matches the shape or could match once unread content is included.
    /// On failure, `path` points to the error.
    fn fits(&self, value: &Value, shape: &Shape, path: &mut Vec<String>) -> bool {
        let extent = self.extent(path);
        // Objects merge with objects and lists with lists, so known members must still match the
        // shape. Other values can be replaced entirely.
        let merges = match shape {
            Shape::Object(..) | Shape::Map(_) | Shape::Tagged(..) => value.is_object(),
            Shape::List(..) | Shape::BoundedList(..) => value.is_array(),
            Shape::OneOf(_) => true,
            _ => false,
        };
        if extent == Extent::Replaceable && !merges {
            return true;
        }
        let open = extent != Extent::Whole;
        match shape {
            Shape::Switch => value.is_boolean(),
            Shape::Positive => value.as_f64().is_some_and(|n| n > 0.0),
            Shape::PositiveWhole => whole(value).is_some_and(|n| n > 0.0),
            Shape::Count => whole(value).is_some_and(|n| n >= 0.0),
            Shape::Whole(least, most) => {
                whole(value).is_some_and(|n| (*least as f64..=*most as f64).contains(&n))
            }
            Shape::Integer(least, most) => value
                .as_i64()
                .is_some_and(|n| (*least..=*most).contains(&n)),
            Shape::Between(least, most) => value
                .as_f64()
                .is_some_and(|n| (*least..=*most).contains(&n)),
            Shape::Text => value.is_string(),
            Shape::Filled => value.as_str().is_some_and(|text| !text.is_empty()),
            Shape::Utf16Length(least, most) | Shape::TrimmedUtf16Length(least, most) => {
                value.as_str().is_some_and(|text| {
                    let text = if matches!(shape, Shape::TrimmedUtf16Length(..)) {
                        text.trim()
                    } else {
                        text
                    };
                    (*least..=*most).contains(&text.encode_utf16().count())
                })
            }
            Shape::Address => value.as_str().is_some_and(is_address),
            Shape::Word(words) => value.as_str().is_some_and(|text| words.contains(&text)),
            Shape::Scalar => value.is_string() || value.is_number() || value.is_boolean(),
            Shape::ShellChoice => {
                value == &Value::Bool(true) || value.as_str().is_some_and(|text| !text.is_empty())
            }
            Shape::List(item, least) | Shape::BoundedList(item, least, _) => {
                value.as_array().is_some_and(|items| {
                    (open || items.len() >= *least)
                        && !matches!(shape, Shape::BoundedList(_, _, most) if items.len() > *most)
                        && items
                            .iter()
                            .enumerate()
                            .all(|(n, value)| self.inside(&n.to_string(), value, item, path))
                })
            }
            Shape::Map(item) => value.as_object().is_some_and(|members| {
                members
                    .iter()
                    .all(|(key, value)| self.inside(key, value, item, path))
            }),
            Shape::Object(fields, others) => value.as_object().is_some_and(|members| {
                fields.iter().all(|field| match members.get(field.name) {
                    Some(value) => self.inside(field.name, value, &field.shape, path),
                    None => open || !field.required,
                }) && members.iter().all(|(key, value)| {
                    if fields.iter().any(|field| field.name == key) {
                        return true;
                    }
                    match others {
                        Others::Ignored => true,
                        Others::Refused => {
                            path.push(key.clone());
                            false
                        }
                        Others::Shaped(shape) => self.inside(key, value, shape, path),
                    }
                })
            }),
            Shape::Tagged(tag, choices) => {
                let Some(members) = value.as_object() else {
                    return false;
                };
                let kind = members.get(*tag);
                // Check the field that selects the shape separately, then check the remaining
                // fields against that shape.
                let mut rest = members.clone();
                rest.remove(*tag);
                let rest = Value::Object(rest);
                path.push((*tag).to_owned());
                let undecided = kind.map_or(open, |_| self.extent(path) == Extent::Replaceable);
                path.pop();
                if undecided {
                    return self.any(&rest, choices.iter().map(|(_, shape)| shape), path);
                }
                let Some(shape) = kind.and_then(|kind| tagged(choices, kind)) else {
                    path.extend(kind.map(|_| (*tag).to_owned()));
                    return false;
                };
                self.fits(&rest, shape, path)
            }
            Shape::Nullable(shape) => value.is_null() || self.fits(value, shape, path),
            Shape::OneOf(choices) => self.any(value, choices.iter(), path),
            Shape::Any => true,
        }
    }

    /// Checks one member. Restores the original path on success and leaves the offending key in the
    /// path on failure.
    fn inside(&self, key: &str, value: &Value, shape: &Shape, path: &mut Vec<String>) -> bool {
        path.push(key.to_owned());
        let valid = self.fits(value, shape, path);
        if valid {
            path.pop();
        }
        valid
    }
}

/// Returns the shape whose tag matches `kind`, or `None` for an unrecognized tag.
fn tagged<'s>(choices: &'s [(&'static str, Shape)], kind: &Value) -> Option<&'s Shape> {
    let mut named = choices.iter().filter(|(name, _)| kind == name);
    named.next().map(|(_, shape)| shape)
}

/// Checks whether the field table covers this path. After [`fits`] fails, this distinguishes an
/// invalid value from an unknown key that a newer version may have added.
pub(crate) fn describes(shape: &Shape, path: &[String]) -> bool {
    let Some((key, rest)) = path.split_first() else {
        return true;
    };
    match shape {
        Shape::List(item, _) | Shape::BoundedList(item, ..) | Shape::Map(item) => {
            describes(item, rest)
        }
        Shape::Object(fields, others) => match fields.iter().find(|field| field.name == key) {
            Some(field) => describes(&field.shape, rest),
            None => match others {
                Others::Ignored => true,
                Others::Refused => false,
                Others::Shaped(shape) => describes(shape, rest),
            },
        },
        Shape::Tagged(tag, choices) => {
            key == tag || choices.iter().any(|(_, shape)| describes(shape, path))
        }
        Shape::Nullable(shape) => describes(shape, path),
        Shape::OneOf(choices) => choices.iter().any(|shape| describes(shape, path)),
        Shape::Any => true,
        // Scalar values contain no other keys.
        _ => false,
    }
}

/// A single mismatch with the expected format.
pub(crate) struct Mismatch {
    /// The path to the error, with keys listed from outermost to innermost and indices for lists.
    pub path: Vec<String>,
    /// The field table doesn't recognize this key. A newer version may already support it.
    pub unknown: bool,
}

/// Checks the entire configuration against `root` and returns the locations of up to `limit`
/// mismatches.
pub(crate) fn mismatches(data: &Value, root: &Shape, limit: usize) -> Vec<Mismatch> {
    search(data, root, limit, Check { extent: None })
}

/// Checks the entire configuration with `extent` indicating whether all content at each path was
/// read. Returns only errors that would persist even with the unread content.
pub(crate) fn lasting_mismatches(
    data: &Value,
    root: &Shape,
    limit: usize,
    extent: ExtentAt<'_>,
) -> Vec<Mismatch> {
    let extent = Some(extent);
    search(data, root, limit, Check { extent })
}

/// Starts the search at the outermost level.
fn search(data: &Value, root: &Shape, limit: usize, check: Check<'_>) -> Vec<Mismatch> {
    let mut found = Vec::new();
    Search { root, limit, check }.inspect(data, root, &mut Vec::new(), &mut found);
    found
}

/// Searches for mismatches one level at a time.
struct Search<'a> {
    root: &'a Shape,
    limit: usize,
    check: Check<'a>,
}

impl Search<'_> {
    /// Skips valid sections. Checks invalid objects and lists one item at a time, preserving the
    /// original indices without removing values and rechecking.
    fn inspect(
        &self,
        data: &Value,
        shape: &Shape,
        path: &mut Vec<String>,
        found: &mut Vec<Mismatch>,
    ) {
        if found.len() >= self.limit {
            return;
        }
        let mut wrong = path.clone();
        if self.check.fits(data, shape, &mut wrong) {
            return;
        }
        let failure = wrong.split_off(path.len());
        let mut visit = |name: &str, value: &Value, child: Option<&Shape>| {
            path.push(name.to_owned());
            if let Some(child) = child {
                self.inspect(value, child, path, found);
            } else if found.len() < self.limit {
                found.push(Mismatch {
                    path: path.clone(),
                    unknown: true,
                });
            }
            path.pop();
        };
        match (shape, data) {
            (Shape::Object(fields, others), Value::Object(map)) => {
                for (key, value) in map {
                    let child = fields.iter().find(|f| f.name == key).map(|f| &f.shape);
                    match (child, *others) {
                        (Some(child), _) | (None, Others::Shaped(child)) => {
                            visit(key, value, Some(child))
                        }
                        (None, Others::Ignored) => {}
                        (None, Others::Refused) => visit(key, value, None),
                    }
                }
                // A missing required field puts the error on the object itself.
                if !failure.is_empty() {
                    return;
                }
            }
            (Shape::Map(item), Value::Object(map)) => {
                for (key, value) in map {
                    visit(key, value, Some(item));
                }
                return;
            }
            (Shape::List(item, _) | Shape::BoundedList(item, ..), Value::Array(list))
                if !failure.is_empty() =>
            {
                for (i, value) in list.iter().enumerate() {
                    visit(&i.to_string(), value, Some(item));
                }
                return;
            }
            _ => {}
        }
        let mut path = path.clone();
        path.extend(failure);
        let unknown = !describes(self.root, &path);
        found.push(Mismatch { path, unknown });
    }
}

/// Lists what's expected at the `path` of the invalid `value`. Includes each alternative and omits
/// shapes that can't be described clearly.
pub(crate) fn expected(root: &Shape, path: &[String], value: &Value) -> Vec<Expected> {
    let mut found = Vec::new();
    collect_expected(root, path, value, &mut found);
    found
}

/// Follows `path` to the corresponding shape and translates it into a description for the user.
fn collect_expected(shape: &Shape, path: &[String], value: &Value, found: &mut Vec<Expected>) {
    let mut add = |expected: Expected| {
        if !found.contains(&expected) {
            found.push(expected);
        }
    };
    if let Some((key, rest)) = path.split_first() {
        match shape {
            Shape::List(item, _) | Shape::BoundedList(item, ..) | Shape::Map(item) => {
                collect_expected(item, rest, value, found)
            }
            Shape::Object(fields, others) => {
                match (fields.iter().find(|field| field.name == key), others) {
                    (Some(field), _) => collect_expected(&field.shape, rest, value, found),
                    (None, Others::Shaped(shape)) => collect_expected(shape, rest, value, found),
                    (None, Others::Ignored | Others::Refused) => {}
                }
            }
            Shape::Tagged(tag, choices) if tag == key => {
                for (name, _) in *choices {
                    add(Expected::Word {
                        text: (*name).to_owned(),
                    });
                }
            }
            Shape::Tagged(_, choices) => {
                for (_, shape) in *choices {
                    collect_expected(shape, path, value, found);
                }
            }
            Shape::Nullable(shape) => collect_expected(shape, path, value, found),
            Shape::OneOf(choices) => {
                for shape in *choices {
                    collect_expected(shape, path, value, found);
                }
            }
            _ => {}
        }
        return;
    }
    match shape {
        Shape::Switch => add(Expected::Switch),
        Shape::Positive => add(Expected::Positive),
        Shape::Between(f64::MIN, f64::MAX) => add(Expected::Number),
        Shape::Between(least, most) => add(Expected::Between {
            least: least.to_string(),
            most: (*most < f64::MAX).then(|| most.to_string()),
        }),
        Shape::PositiveWhole => add(Expected::Whole {
            least: 1,
            most: i64::MAX,
        }),
        Shape::Count => add(Expected::Whole {
            least: 0,
            most: i64::MAX,
        }),
        Shape::Whole(least, most) | Shape::Integer(least, most) => add(Expected::Whole {
            least: *least,
            most: *most,
        }),
        Shape::Text
        | Shape::Filled
        | Shape::Utf16Length(..)
        | Shape::TrimmedUtf16Length(..)
        | Shape::Address => add(Expected::Text),
        Shape::Word(words) => {
            for word in *words {
                add(Expected::Word {
                    text: (*word).to_owned(),
                });
            }
        }
        Shape::List(..) | Shape::BoundedList(..) => add(Expected::List),
        Shape::Object(fields, _) => {
            let absent = |field: &&Field| field.required && value.get(field.name).is_none();
            match value.as_object().map(|_| fields.iter().find(absent)) {
                Some(Some(field)) => add(Expected::Field {
                    name: field.name.to_owned(),
                }),
                Some(None) => {}
                None => add(Expected::Table),
            }
        }
        Shape::Tagged(tag, choices) if value.is_object() => match value.get(tag) {
            Some(kind) => {
                if let Some(shape) = tagged(choices, kind) {
                    collect_expected(shape, path, value, found);
                }
            }
            None => add(Expected::Field {
                name: (*tag).to_owned(),
            }),
        },
        Shape::Map(_) | Shape::Tagged(..) => add(Expected::Table),
        Shape::Nullable(shape) => collect_expected(shape, path, value, found),
        Shape::OneOf(choices) => {
            for shape in *choices {
                collect_expected(shape, path, value, found);
            }
        }
        Shape::Scalar | Shape::ShellChoice | Shape::Any => {}
    }
}

/// Checks for a valid scheme followed by a colon and at least one character other than `/`.
fn is_address(url: &str) -> bool {
    url.split_once(':').is_some_and(|(scheme, rest)| {
        scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
            && !rest.trim_start_matches('/').is_empty()
    })
}

/// Returns a value in JavaScript's safe integer range if it has no fractional part. `1.0`
/// qualifies.
fn whole(value: &Value) -> Option<f64> {
    const SAFE: f64 = 9_007_199_254_740_991.0;
    value
        .as_f64()
        .filter(|n| n.fract() == 0.0 && n.abs() <= SAFE)
}
