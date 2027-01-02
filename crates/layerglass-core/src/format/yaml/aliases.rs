//! Expands YAML anchors within a fixed budget. Each copy retains the source position of the anchor
//! definition so secrets and navigation still point to the actual content.

use crate::format::json::{Error, Json, Member, Node};

/// The combined limit on extra nodes and text bytes for a typical small set of aliases, expressed
/// as a multiple of the input size in bytes.
const EXPANSION_FACTOR: usize = 16;
/// The minimum expansion budget for short files so their length doesn't rule out even a few
/// aliases.
const MIN_EXPANSION: usize = 16_384;

/// The remaining number of nodes and string bytes that can be copied in one parse. Limits
/// multiplicative growth from nested aliases.
pub(super) struct Budget {
    /// The remaining copy budget. Each node and each byte of string data counts against it.
    left: usize,
}

impl Budget {
    /// Sets the budget from the source length. Input files already have a 4 MiB parsing limit. This
    /// budget separately limits alias expansion.
    pub(super) fn new(bytes: usize) -> Self {
        Self {
            left: bytes.saturating_mul(EXPANSION_FACTOR).max(MIN_EXPANSION),
        }
    }

    /// Copies a fully parsed anchor value. If the budget runs out, reports `YamlAliasLimit` at the
    /// original source location that exceeded it.
    pub(super) fn copy(&mut self, source: &Node, depth: usize) -> Result<Node, Error> {
        if depth > super::MAX_DEPTH {
            return Err(Error {
                at: source.start,
                code: crate::model::ParseErrorCode::TooDeep,
            });
        }
        self.take(1, source.start)?;
        let value = match &source.value {
            Json::Null => Json::Null,
            Json::Bool(value) => Json::Bool(*value),
            Json::String(text) => Json::String(self.text(text, source.start)?),
            Json::Number(text) => Json::Number(self.text(text, source.start)?),
            Json::Array(items) => Json::Array(
                items
                    .iter()
                    .map(|node| self.copy(node, depth + 1))
                    .collect::<Result<_, _>>()?,
            ),
            Json::Object(members) => Json::Object(
                members
                    .iter()
                    .map(|member| {
                        Ok(Member {
                            name: self.text(&member.name, member.name_at.start)?,
                            name_at: member.name_at.clone(),
                            value: self.copy(&member.value, depth + 1)?,
                        })
                    })
                    .collect::<Result<_, Error>>()?,
            ),
        };
        Ok(Node {
            start: source.start,
            end: source.end,
            string_span: source.string_span.clone(),
            path_id: source.path_id.clone(),
            value,
        })
    }

    /// Deducts the string's byte length from the budget before copying it.
    fn text(&mut self, text: &str, at: usize) -> Result<String, Error> {
        self.take(text.len(), at)?;
        Ok(text.to_owned())
    }

    /// Deducts the requested amount from the budget. On failure, points to the source text that hit
    /// the limit.
    fn take(&mut self, amount: usize, at: usize) -> Result<(), Error> {
        self.left = self
            .left
            .checked_sub(amount)
            .ok_or_else(|| super::alias_error(at))?;
        Ok(())
    }
}
