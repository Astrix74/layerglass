//! Pure rules for merging Codex configuration. Readers supply parsed sources. Ordinary
//! configuration and managed requirements use the same value tree representation, which preserves
//! the source of each value. The rules follow the official config-basic, config-advanced, and
//! enterprise/managed-configuration guides.

/// Restrictions the credential broker imposes on project configuration.
mod broker;
pub(super) use broker::Broker;
/// Key-specific merge rules for legacy names, feature switches, and keys a repository can't set.
pub(super) mod keys;
/// Fallbacks for values outside the choices an administrator allows.
pub(super) mod limits;
/// Provider restrictions imposed by the administrator.
pub(in crate::tools::codex) mod providers;
/// Values enforced by the administrator and entries replaced in full.
pub(crate) mod requirements;
/// The complete value tree that borrows original nodes and its representation in the report.
mod value;

pub(crate) use value::Value;

use crate::model::{ConfigDomain, Source};
use crate::reading::Opened;

/// Configuration one physical file supplies to this layer. In a linked worktree, hooks come from
/// the corresponding file in the main checkout and other keys come from the worktree. See
/// <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/loader/mod.rs#L2134-L2160>.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum LayerKeys {
    /// An ordinary configuration layer supplies the file's entire configuration.
    All,
    /// The linked worktree's configuration file supplies all keys except `hooks`.
    Worktree,
    /// The corresponding file in the main checkout supplies only `hooks`.
    MainHooks,
}

impl LayerKeys {
    /// Checks whether this file supplies the top-level key. Merging and source lookup share this
    /// check.
    pub(crate) fn includes(self, key: &str) -> bool {
        match self {
            Self::All => true,
            Self::Worktree => key != "hooks",
            Self::MainHooks => key == "hooks",
        }
    }
}

/// Adds each layer to the merged tree in order. The original nodes stay unchanged, so line numbers
/// and secret indices always belong to the original file.
pub(super) fn merge<'a>(
    layers: impl IntoIterator<Item = (&'a Opened, Source, LayerKeys)>,
    domain: ConfigDomain,
    broker: Option<&Broker>,
) -> Option<Value<'a>> {
    let project_rules = domain == ConfigDomain::Config;
    let mut merged: Option<Value<'_>> = None;
    for (opened, source, provided) in layers {
        let read = std::rc::Rc::new(opened.json()?);
        let in_project = project_rules && source == Source::Project;
        let mut next = Value::read_keys(&read, read.node, source, |key| {
            !in_project || provided.includes(key)
        });
        if in_project && let Some(broker) = broker {
            keys::drop_ignored(&mut next, &mut Vec::new(), broker);
        }
        keys::rename(&mut next, !project_rules);
        match &mut merged {
            Some(value) if !project_rules => requirements::merge(value, next),
            Some(value) => value.merge(next),
            None => merged = Some(next),
        }
    }
    merged
}
