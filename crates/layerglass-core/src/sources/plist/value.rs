//! Reads plist values as JSON within fixed limits. Uses the plist serde interface to preserve its
//! conversions for dates, Data, and UID. Checks the budget at each level, node, and stretch of
//! text. Repeated references in binary plists count toward the expanded size.

use std::{cell::Cell, fmt, io::Cursor};

use serde::de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Number, Value};

use crate::fs::read_scope::MAX_FILE_BYTES;
use crate::model::FileState;

/// Maximum nesting depth for dictionaries and arrays. The parser stops at 128 levels with an error
/// indistinguishable from a format error. A lower limit here lets us report excessive nesting as a
/// limit violation.
const MAX_DEPTH: usize = 100;

/// A fully decoded configuration. The outer layer handles final serialization.
pub(super) struct Config(pub Value);

thread_local! {
    /// The stable plist serde interface doesn't expose custom error types. Tracks only whether this
    /// thread exhausted its read budget.
    static LIMITED: Cell<bool> = const { Cell::new(false) };
}

/// Parses the bytes already read. Distinguishes budget exhaustion from decoding failure and keeps
/// raw errors in the reader.
pub(super) fn read(bytes: Vec<u8>) -> Result<Config, FileState> {
    LIMITED.set(false);
    let parsed = plist::from_reader(Cursor::new(bytes));
    let limited = LIMITED.replace(false);
    parsed.map_err(|_| {
        if limited {
            FileState::TooLarge
        } else {
            FileState::InvalidPlist
        }
    })
}

impl<'de> Deserialize<'de> for Config {
    /// Builds the root node from the plist serde reader. All descendants share one expansion
    /// budget.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let mut remaining = MAX_FILE_BYTES as usize;
        Node {
            remaining: &mut remaining,
            depth: 0,
        }
        .deserialize(deserializer)
        .map(Self)
    }
}

/// The current node tracks its own depth and shares the remaining expansion budget.
struct Node<'a> {
    /// The budget shared by all descendants. Both nodes and text consume it.
    remaining: &'a mut usize,
    /// Number of enclosing dictionaries or arrays. The document root is at depth 0.
    depth: usize,
}

impl Node<'_> {
    /// Charges `bytes` against the expansion budget. Returns a fixed error without input content if
    /// the charge exceeds the budget.
    fn spend<E: de::Error>(&mut self, bytes: usize) -> Result<(), E> {
        *self.remaining = self.remaining.checked_sub(bytes).ok_or_else(|| {
            LIMITED.set(true);
            E::custom("configuration exceeds the size limit")
        })?;
        Ok(())
    }

    /// Checks depth before entering a dictionary or array. Even an empty container counts as one
    /// level.
    fn enter<E: de::Error>(&self) -> Result<(), E> {
        if self.depth >= MAX_DEPTH {
            LIMITED.set(true);
            return Err(E::custom("configuration nesting exceeds the limit"));
        }
        Ok(())
    }

    /// Borrows the same budget for a child one level deeper.
    fn child(&mut self) -> Node<'_> {
        Node {
            remaining: self.remaining,
            depth: self.depth + 1,
        }
    }
}

impl<'de> DeserializeSeed<'de> for Node<'_> {
    /// A JSON node that passed the depth and expansion checks.
    type Value = Value;

    /// Accounts for the node itself before reading it according to its actual plist type.
    fn deserialize<D: Deserializer<'de>>(mut self, deserializer: D) -> Result<Value, D::Error> {
        self.spend(1)?;
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Node<'_> {
    /// The JSON value produced by this visitor.
    type Value = Value;

    /// Supplies serde with a fixed description for type mismatches without including the input
    /// text.
    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a configuration value")
    }

    /// Preserves Boolean values.
    fn visit_bool<E: de::Error>(self, value: bool) -> Result<Value, E> {
        Ok(Value::Bool(value))
    }

    /// Preserves signed integers.
    fn visit_i64<E: de::Error>(self, value: i64) -> Result<Value, E> {
        Ok(Value::Number(value.into()))
    }

    /// Preserves unsigned integers, including values above the maximum positive i64.
    fn visit_u64<E: de::Error>(self, value: u64) -> Result<Value, E> {
        Ok(Value::Number(value.into()))
    }

    /// Preserves finite real numbers and rejects infinities and NaN, which JSON can't represent.
    fn visit_f64<E: de::Error>(self, value: f64) -> Result<Value, E> {
        Number::from_f64(value)
            .map(Value::Number)
            .ok_or_else(|| E::custom("configuration contains a non-finite number"))
    }

    /// Charges the full byte count before copying a borrowed string.
    fn visit_str<E: de::Error>(mut self, value: &str) -> Result<Value, E> {
        self.spend(value.len())?;
        Ok(Value::String(value.to_owned()))
    }

    /// Counts previously allocated strings against the expansion budget too.
    fn visit_string<E: de::Error>(mut self, value: String) -> Result<Value, E> {
        self.spend(value.len())?;
        Ok(Value::String(value))
    }

    /// Converts plist Data to a byte array. Checks the expansion budget before allocating the
    /// array.
    fn visit_bytes<E: de::Error>(mut self, value: &[u8]) -> Result<Value, E> {
        // serde_json represents plist Data as a byte array. Reserve up to four bytes for each
        // number and its separator.
        self.spend(value.len().saturating_mul(4))?;
        Ok(Value::Array(
            value
                .iter()
                .map(|byte| Value::Number((*byte).into()))
                .collect(),
        ))
    }

    /// Applies the same byte array checks to previously allocated Data.
    fn visit_byte_buf<E: de::Error>(self, value: Vec<u8>) -> Result<Value, E> {
        self.visit_bytes(&value)
    }

    /// Reads list items in order. Each recursive read draws on the same budget.
    fn visit_seq<A: SeqAccess<'de>>(mut self, mut sequence: A) -> Result<Value, A::Error> {
        self.enter()?;
        let mut values = Vec::new();
        while let Some(value) = sequence.next_element_seed(self.child())? {
            values.push(value);
        }
        Ok(Value::Array(values))
    }

    /// Counts dictionary keys against the text budget and sorts members by key to keep the display
    /// and version stable.
    fn visit_map<A: MapAccess<'de>>(mut self, mut map: A) -> Result<Value, A::Error> {
        self.enter()?;
        let mut values = Map::new();
        while let Some(key) = map.next_key::<String>()? {
            self.spend(key.len())?;
            let value = map.next_value_seed(self.child())?;
            values.insert(key, value);
        }
        Ok(Value::Object(values))
    }
}
