//! The Improve backend sends review instructions and selected sessions to the user's own tool and
//! checks its suggestions. Once the user accepts a suggestion, the backend asks the tool to edit
//! the files and can undo the changes.
//!
//! Only this crate may start programs or modify user files. Only `run` may start programs, and only
//! `change` may write user files. `clippy.toml` prohibits these operations elsewhere. See [ADR
//! 0004](../../../docs/adr/0004-improve-module.md) for each module's responsibilities.

#[cfg(feature = "ffi")]
uniffi::setup_scaffolding!();

/// Backs up files, compares versions, and undoes changes the user accepted.
mod change;
/// Records the message group numbers read and actually sent on each pass. Combines coverage across
/// successful reviews.
mod coverage;
/// Checks whether the same issue recurs after a suggestion is applied.
mod follow_up;
/// Organizes session evidence, rules, and existing suggestions.
mod material;
/// Types for suggestions, reviews, and changes.
pub mod model;
/// Manages reviews, discussions, and changes. Provides entry points for the interface.
mod reviews;
/// Starts the user's tool, reads its output, and handles cancellation and timeouts.
mod run;
/// Stores reviews, suggestions, changes, and automatic review times.
mod store;
/// Verifies and merges the tool's response one item at a time.
mod verdict;

pub use reviews::{
    Acceptance, DialogueRequest, DialogueTarget, DraftAction, Reading, Request, ReviewError,
    ReviewListener, Reviews,
};

#[cfg(test)]
#[path = "../tests/unit/fixture.rs"]
mod fixture;
