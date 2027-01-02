//! Tools handle MCP servers with the same name differently. Rules compare declarations only within
//! the current scan and retain no connection parameters.
use super::{
    At, Discovery, Fact,
    declarations::{Origin, State::*},
    json::Document,
};
use crate::model::declaration::{Category, Reason, Scope};
use serde_json::Value;
use std::collections::HashMap;

/// Input for parsing one connection. The callback borrows the node only for its duration. Addresses
/// and commands stay out of the report.
pub(crate) struct Entry<'a> {
    pub(crate) file: usize,
    /// The original name for comparisons and tool-specific checks, such as reserved names.
    pub(crate) name: &'a str,
    pub(crate) node: &'a Value,
    pub(crate) at: At,
    /// A lower layer has a record with the same name.
    pub(crate) has_previous: bool,
}

/// The tool determines the connection and whether it's enabled. The shared comparator adds
/// references to declarations with the same name.
pub(crate) struct Decision {
    /// Preliminary selection state. The final decision also depends on whether the connection is
    /// valid and enabled.
    pub(crate) state: super::declarations::State,
    pub(crate) reason: Reason,
    pub(crate) valid: bool,
    pub(crate) enabled: bool,
    /// The current declaration inherits the connection from a lower layer.
    pub(crate) inherited: bool,
    /// Marks a valid lower-layer declaration unconfirmed when the launch entry point is uncertain.
    pub(crate) uncertain: bool,
}

/// The last retained declaration, including its validity and enabled state. Inheriting a connection
/// requires no credential copies.
#[derive(Clone, Copy)]
pub(crate) struct Server {
    /// Links to a lower layer in the same scan.
    pub(crate) origin: Origin,
    /// Whether the connection definition is valid.
    pub(crate) valid: bool,
    /// Used when the project changes only part of the tool scope without specifying whether the
    /// server is enabled.
    pub(crate) enabled: bool,
}

/// Parsing state across the layers of one tool. Each tool and project gets its own state.
#[derive(Default)]
pub(crate) struct Servers {
    /// Compares full names because masked display names can't establish identity.
    names: HashMap<String, Server>,
    /// A missing file needed for evaluation leaves lower-priority results unconfirmed.
    pub missing: Option<usize>,
    /// Only tools that let a complete higher-layer connection replace lower declarations can ignore
    /// earlier gaps.
    pub(crate) replaces_lower: bool,
    /// The CLI gives user-level servers precedence over others with the same name. Gaps in project
    /// configuration leave these verified user connections intact.
    pub(crate) user_first: bool,
    /// The tool discards invalid declarations individually and keeps using lower-layer connections
    /// with the same name.
    pub(crate) drops_invalid: bool,
}

/// Checks only for a nonempty connection declaration. Performs no network, command, or credential
/// checks.
pub(crate) fn address(node: &Value, key: &str) -> bool {
    node.get(key)
        .and_then(Value::as_str)
        .is_some_and(|s| !s.trim().is_empty())
}

impl Servers {
    /// Retrieves evidence of the lower-layer connection. Actual connection parameters aren't stored
    /// here.
    pub(crate) fn previous(&self, name: &str) -> Option<Server> {
        self.names.get(name).copied()
    }

    /// Allocates budget per item and tracks sources with the same name. The tool specifies the
    /// container, reserved names, and connection validity.
    pub(crate) fn group(
        &mut self,
        scan: &mut Discovery<'_>,
        file: usize,
        doc: &Document,
        pointer: &str,
        skip: Option<&str>,
        decide: impl Fn(&mut Self, &mut Discovery<'_>, Entry<'_>) -> Option<Decision>,
    ) {
        let Some(map) = doc.data.pointer(pointer) else {
            return;
        };
        let Some(entries) = map.as_object() else {
            if !self.drops_invalid {
                self.missing = Some(file);
            }
            scan.record(
                file,
                Fact::new(
                    Category::Mcp,
                    Category::Mcp.key(),
                    Invalid,
                    Reason::InvalidDeclaration,
                    doc.at_pointer(pointer),
                ),
            );
            return;
        };
        let entries = entries
            .iter()
            .filter(|(name, _)| skip != Some(name.as_str()))
            .map(|(name, node)| {
                let at = doc.at_pointer(&format!("{pointer}{}", super::json::pointer(&[name])));
                (name, node, at)
            });
        self.entries(scan, file, entries, decide);
    }

    /// Compares servers by the names the rules use and retains each name's location in the original
    /// file.
    pub(crate) fn entries<'a>(
        &mut self,
        scan: &mut Discovery<'_>,
        file: usize,
        entries: impl IntoIterator<Item = (&'a String, &'a Value, At)>,
        decide: impl Fn(&mut Self, &mut Discovery<'_>, Entry<'_>) -> Option<Decision>,
    ) {
        for (name, node, at) in entries {
            if scan.remaining_facts == 0 {
                scan.catalog.incomplete = true;
                self.missing = Some(file);
                break;
            }
            let previous = self.names.get(name).copied();

            let Some(Decision {
                mut state,
                mut reason,
                enabled,
                valid,
                inherited,
                uncertain,
            }) = decide(
                self,
                scan,
                Entry {
                    file,
                    name,
                    node,
                    at: at.clone(),
                    has_previous: previous.is_some(),
                },
            )
            else {
                continue;
            };
            if !valid {
                state = Invalid;
                if reason != Reason::MissingConnection {
                    reason = Reason::InvalidDeclaration
                }
            } else if !enabled && state == Selected {
                state = Disabled;
            }
            let mut fact = Fact::new(Category::Mcp, name, state, reason, at);
            if !valid && self.drops_invalid {
                scan.record(file, fact);
                continue;
            }
            if let Some(lower) = previous {
                fact.related = Some(lower.origin.file as u32);
                if lower.valid && !valid {
                    scan.fact(lower.origin)
                        .set(Unconfirmed, Reason::IncompleteSource, Some(file));
                } else if lower.valid {
                    let prior = scan.fact(lower.origin);
                    if uncertain {
                        prior.set(Unconfirmed, reason, Some(file));
                    } else {
                        prior.set(
                            Overridden,
                            if inherited {
                                Reason::InheritedConnection
                            } else {
                                Reason::HigherPriority
                            },
                            Some(file),
                        );
                        // Unconfirmed declarations keep their own conditions, such as waiting for
                        // project trust.
                        if !inherited && fact.state != Unconfirmed {
                            fact.reason = Reason::HigherPriority;
                        }
                    }
                }
            }
            if let Some(origin) = scan.record(file, fact) {
                self.names.insert(
                    name.clone(),
                    Server {
                        origin,
                        valid,
                        enabled,
                    },
                );
            }
        }
    }

    /// Keeps remaining candidates from appearing as confirmed selections after a read failure.
    pub(crate) fn finish(self, scan: &mut Discovery<'_>) {
        if let Some(gap) = self.missing {
            for server in self.names.into_values().filter(|s| s.valid) {
                let personal = |i: usize| {
                    matches!(
                        scan.catalog.files[i].scope,
                        Scope::Personal | Scope::Compatibility
                    )
                };
                if self.replaces_lower && gap < server.origin.file
                    || self.user_first && personal(server.origin.file) && !personal(gap)
                {
                    continue;
                }
                let fact = scan.fact(server.origin);
                if matches!(fact.state, Selected | Disabled) {
                    fact.set(
                        Unconfirmed,
                        Reason::IncompleteSource,
                        (gap != server.origin.file).then_some(gap),
                    );
                }
            }
        }
    }
}
