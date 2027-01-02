//! Organizes the settings resolved by the tool for the project page. Retains each declaration's ID
//! and the reason any declaration was skipped.
use crate::format::position::count;
use crate::model::declaration::{Category, Content, State};
use crate::model::{
    ConfigDomain, Declaration, Detail, ExcludedSetting, Item, Kind, KindId, LayeredFile, MergeHow,
    MergedKey, ProjectSettings, SettingExclusion,
};
use crate::reading::JsonFile;
use crate::sources::{At, SourceFile};
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashSet};

/// Only effective declarations can supply values for settings with the same name. When several take
/// effect together, preserves the original declarations for the interface to show separately.
fn merged_key(rows: &[(&Item, &Declaration)]) -> Option<MergedKey> {
    let mut selected = rows.iter().filter(|(_, d)| d.state == State::Selected);
    let (winner, declaration) = *selected.next()?;
    let Some(Content::Setting(setting)) = &declaration.content else {
        return None;
    };
    let combined = selected.next().is_some();
    Some(MergedKey {
        key: winner.name.clone(),
        winner: winner.id.clone(),
        all: rows.iter().map(|(item, _)| item.id.clone()).collect(),
        how: if combined {
            MergeHow::Combined
        } else {
            MergeHow::Wins
        },
        value: (!combined).then(|| setting.value.clone()),
    })
}

/// A setting's position in load order and in the source text. File registration and object
/// traversal may follow different orders.
pub(super) struct Position {
    priority: u32,
    file: usize,
    offset: usize,
    separate: bool,
}

impl Position {
    /// Uses registration order when the rules specify no load order. Lists decisions about the
    /// whole file before individual keys.
    pub(super) fn new(
        source: &SourceFile,
        file: usize,
        at: &At,
        read: Option<&JsonFile<'_>>,
    ) -> Self {
        let offset = match at {
            At::Path(path) | At::Field(path) => read
                .and_then(|r| r.node.at(path))
                .map_or(0, |node| node.start),
            _ => 0,
        };
        Self {
            priority: source.position.unwrap_or_else(|| count(file + 1)),
            file,
            offset,
            separate: matches!(
                source.kind,
                Category::AgentSettings
                    | Category::TerminalSettings
                    | Category::KeyboardShortcuts
                    | Category::Permissions
            ),
        }
    }
}

/// Pairs each setting row with its position in registration order. Lists standalone files
/// separately. Compares regular setting keys only when both category and name match.
pub(super) fn settings(kinds: &[Kind], order: Vec<Position>) -> ProjectSettings {
    let mut apart = Vec::new();
    let mut rows = Vec::new();
    let items = kinds
        .iter()
        .filter(|k| k.id == KindId::Settings)
        .flat_map(|k| &k.items);
    for (item, position) in items.zip(order) {
        let Detail::Declaration(d) = &item.detail else {
            continue;
        };
        if position.separate
            || d.category == Category::KeyboardShortcuts
            || matches!(&d.content, Some(Content::Setting(s)) if s.domain != ConfigDomain::Config)
        {
            if !apart.contains(&item.file) {
                apart.push(item.file.clone());
            }
        } else {
            rows.push((item, d, position));
        }
    }
    rows.sort_by_key(|(_, _, at)| (Reverse((at.priority, at.file)), at.offset));
    let mut positions = BTreeMap::new();
    let mut groups = Vec::new();
    for &(item, declaration, _) in &rows {
        if matches!(declaration.state, State::Selected | State::Overridden)
            && matches!(declaration.content, Some(Content::Setting(_)))
        {
            let index = positions
                .entry((declaration.category, item.name.as_str()))
                .or_insert_with(|| {
                    groups.push(Vec::new());
                    groups.len() - 1
                });
            groups[*index].push((item, declaration));
        }
    }
    let merged: Vec<_> = groups
        .iter()
        .filter_map(|group| merged_key(group))
        .collect();
    let counted: HashSet<_> = merged.iter().flat_map(|key| &key.all).collect();
    let mut included = HashSet::new();
    let mut layered = Vec::new();
    let mut not_counted = Vec::new();
    for (item, declaration, _) in rows {
        if !counted.contains(&item.id) {
            not_counted.push(ExcludedSetting {
                item: item.id.clone(),
                reason: SettingExclusion::Rule {
                    state: declaration.state,
                    reason: declaration.reason,
                },
            });
        } else if included.insert(&item.file) {
            layered.push(LayeredFile {
                file: item.file.clone(),
                source: item.source,
            });
        }
    }
    ProjectSettings {
        count: count(merged.len()),
        layered,
        apart,
        unresolved: vec![],
        merged,
        not_counted,
    }
}
