//! One comparison unit can span multiple rows, and one row can supply values for several timeout
//! phases.
//! <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/plugin/observers.ts>
use super::schema::Mode;
use crate::model::declaration::{Reason::*, Scope, State::*};
use crate::sources::{Discovery, declarations::Origin};
use std::collections::BTreeMap;

/// All rows in one file that supply a value for the same unit using the same syntax.
#[derive(Default)]
struct Group {
    rows: Vec<Origin>,
    replaced_alias: bool,
}

/// Groups rows by file and syntax. Compares legacy and current names within each file before
/// comparing files.
#[derive(Default)]
struct Unit {
    groups: BTreeMap<(usize, u8), Group>,
    merge: bool,
    additive: bool,
}

/// Comparison records for one scan. Tracks unreadable files separately by the scope they could
/// affect.
#[derive(Default)]
pub(super) struct Comparison {
    units: BTreeMap<String, Unit>,
    formats: Vec<Format>,
    gap: Option<usize>,
    global_gap: Option<usize>,
    base_gap: Option<usize>,
}

/// A boolean resets all formatters. A named item changes just one.
struct Format {
    at: Origin,
    name: Option<String>,
    reset: bool,
    disabled: Option<bool>,
}

impl Comparison {
    /// Gaps outside the personal directory don't affect the updater. Project gaps don't affect
    /// server relay settings either.
    pub(super) fn missing(&mut self, file: usize, scope: Scope) {
        self.gap = Some(file);
        if scope == Scope::Personal {
            self.global_gap = Some(file);
        }
        if !matches!(scope, Scope::Project | Scope::Parent) {
            self.base_gap = Some(file);
        }
    }

    /// Even an experimental setting read separately makes this file the latest source of
    /// experimental flags.
    pub(super) fn experimental(&mut self, file: usize) {
        self.units
            .entry("experimental".into())
            .or_default()
            .groups
            .entry((file, 0))
            .or_default();
    }

    /// Registers a row with every comparison unit it can supply. Legacy forms come first within
    /// each file.
    pub(super) fn add(
        &mut self,
        at: Origin,
        mode: Mode,
        name: &str,
        id: &str,
        disabled: Option<bool>,
    ) {
        let mut put = |key: &str, rank: u8| {
            let unit = self.units.entry(key.to_owned()).or_default();
            unit.additive = matches!(mode, Mode::Append(_));
            unit.merge = unit.additive || matches!(mode, Mode::Provider);
            unit.groups
                .entry((at.file, rank))
                .or_default()
                .rows
                .push(at);
        };
        match mode {
            Mode::Field | Mode::Relay => put(name, 1),
            Mode::Latest(key) => put(key, 1),
            Mode::Alias(key) => put(key, 0),
            Mode::Update => put("update", u8::from(name == "update")),
            Mode::Flag => put("experimental", 0),
            Mode::Append(key) => put(key, 0),
            Mode::Timeout | Mode::LegacyTimeout => {
                let native = matches!(mode, Mode::Timeout);
                if native {
                    put("mcp.timeout.startup", 1);
                }
                put("mcp.timeout.catalog", u8::from(native));
                put("mcp.timeout.execution", u8::from(native));
            }
            Mode::Reference => put(
                &format!("references.{id}"),
                u8::from(name.starts_with("references.")),
            ),
            Mode::Provider => {
                let native = name.starts_with("providers.");
                let key = if native {
                    id
                } else {
                    super::providers::legacy_id(id)
                };
                put(
                    &format!("providers.{key}"),
                    u8::from(key == id) + u8::from(native),
                );
            }
            Mode::Formatter | Mode::EmptyFormatter => self.formats.push(Format {
                reset: matches!(mode, Mode::Formatter) && name == "formatter",
                at,
                name: (name != "formatter").then(|| id.to_owned()),
                disabled,
            }),
            _ => {}
        }
    }

    /// Records overridden rows first, then writes back rows that still take effect for at least one
    /// unit.
    pub(super) fn finish(self, scan: &mut Discovery<'_>, pending: bool) {
        let mut winners = Vec::new();
        for (name, unit) in self.units {
            let gap = match name.as_str() {
                "update" => self.global_gap,
                "experimental.machine_relays" => self.base_gap,
                _ if unit.additive => None,
                _ => self.gap,
            };
            let mut files: BTreeMap<usize, Group> = BTreeMap::new();
            for ((file, _), mut group) in unit.groups {
                if let Some(previous) = files.remove(&file) {
                    for at in previous.rows {
                        scan.fact(at).set(Overridden, HigherPriority, Some(file));
                    }
                    group.replaced_alias = true;
                }
                files.insert(file, group);
            }
            let layers: Vec<_> = files.into_iter().collect();
            for (n, (file, group)) in layers.iter().enumerate() {
                let next = layers.get(n + 1).map(|(file, _)| *file);
                let previous = n.checked_sub(1).map(|i| layers[i].0);
                for &at in &group.rows {
                    if let Some(upper) = next.filter(|_| !unit.merge) {
                        let fact = scan.fact(at);
                        if fact.related.is_none_or(|prior| prior as usize <= upper) {
                            fact.set(Overridden, HigherPriority, Some(upper));
                        }
                        continue;
                    }
                    let result = if let Some(missing) = gap.filter(|missing| missing > file) {
                        (Unconfirmed, IncompleteSource, Some(missing))
                    } else if pending
                        && !unit.additive
                        && name != "update"
                        && !matches!(
                            scan.catalog.files[*file].scope,
                            Scope::System | Scope::Managed
                        )
                    {
                        (Unconfirmed, RuntimeRequired, None)
                    } else if unit.merge && layers.len() > 1 {
                        (Selected, Merged, next.or(previous))
                    } else if let Some(lower) =
                        previous.or_else(|| group.replaced_alias.then_some(*file))
                    {
                        (Selected, HigherPriority, Some(lower))
                    } else {
                        (Selected, DeclaredHere, None)
                    };
                    winners.push((at, result));
                }
            }
        }
        for (at, (state, reason, file)) in winners {
            let fact = scan.fact(at);
            if reason != DeclaredHere || fact.reason != HigherPriority || fact.state == Overridden {
                fact.set(state, reason, file);
            }
        }
        formats(scan, self.formats, self.gap);
    }
}

/// A boolean clears the previous table. Merges items of the same name after the last reset, then
/// checks the last explicit disable switch.
/// <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/plugin/formatter.ts>
fn formats(scan: &mut Discovery<'_>, rows: Vec<Format>, gap: Option<usize>) {
    let mut active: BTreeMap<Option<String>, Vec<Format>> = BTreeMap::new();
    let mut reset = None;
    let mut first_object = None;
    for row in rows {
        let file = row.at.file;
        if let Some(last) = reset.take() {
            scan.fact(last).set(Overridden, HigherPriority, Some(file));
            first_object = Some((file, last.file));
        }
        if let Some((_, lower)) = first_object.filter(|(upper, _)| *upper == file) {
            scan.fact(row.at).set(Selected, HigherPriority, Some(lower));
        }
        if !row.reset {
            active.entry(row.name.clone()).or_default().push(row);
        } else {
            let mut lower = None;
            for prior in std::mem::take(&mut active).into_values().flatten() {
                scan.fact(prior.at)
                    .set(Overridden, HigherPriority, Some(file));
                lower = lower.max(Some(prior.at.file));
            }
            if lower.is_some() {
                scan.fact(row.at).set(Selected, HigherPriority, lower);
            }
            reset = Some(row.at);
        }
    }
    if let Some(at) = reset
        && let Some(file) = gap.filter(|g| *g > at.file)
    {
        scan.fact(at).set(Unconfirmed, IncompleteSource, Some(file));
    }
    for group in active.values() {
        let off = group
            .iter()
            .rev()
            .find(|r| r.disabled.is_some())
            .filter(|r| r.disabled == Some(true));
        for (i, row) in group.iter().enumerate() {
            let fact = scan.fact(row.at);
            if let Some(missing) = gap.filter(|g| *g > row.at.file) {
                fact.set(Unconfirmed, IncompleteSource, Some(missing));
            } else if let Some(switch) = off {
                if switch.at.file == row.at.file {
                    fact.set(Disabled, DeclaredHere, None);
                } else {
                    fact.set(Disabled, SwitchedOff, Some(switch.at.file));
                }
            } else if group.len() > 1 {
                let other = group.get(i + 1).unwrap_or(&group[group.len() - 2]);
                fact.set(Selected, Merged, Some(other.at.file));
            }
        }
    }
}
