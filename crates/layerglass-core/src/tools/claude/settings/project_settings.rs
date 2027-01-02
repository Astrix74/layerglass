//! Builds the project settings table from the tree of effective values computed during the scan.
//! The rules have already resolved precedence, so all that remains is to organize rows and sources
//! for display.

use super::{Effective, Files, ProjectFiles, keys, resolved};
use crate::model::{
    Detail, ExcludedSetting, FileRole, Kind, LayeredFile, MergeHow, MergedKey, ProjectSettings,
    SettingExclusion, SettingTrust,
};
use crate::reading::Builder;
use std::collections::HashMap;

/// Builds the project settings table. `kind` holds the original tool and project settings rows for
/// the original cards, excluded rows, and links to sources.
pub(crate) fn project_settings(
    effective: &Effective,
    kind: &Kind,
    files: &Files,
    own: &ProjectFiles,
    b: &Builder,
) -> ProjectSettings {
    // Index items by ID once here. The original documents are already in precedence order. Append
    // the remaining sources for each path in that order.
    let settings: HashMap<_, _> = kind
        .items
        .iter()
        .filter_map(|item| match &item.detail {
            Detail::Setting(setting) => Some((item.id.as_str(), setting)),
            _ => None,
        })
        .collect();
    let mut merged: Vec<MergedKey> = Vec::new();
    let mut rows: HashMap<Vec<&str>, usize> = HashMap::new();
    let mut not_counted = Vec::new();
    for document in &effective.documents {
        let Some(opened) = b.open(document.file) else {
            continue;
        };
        let Some(read) = opened.json() else {
            continue;
        };
        let role = if document.legacy {
            FileRole::GlobalConfig
        } else {
            FileRole::UserSettings
        };
        for found in keys::keys_of(role, document.node)
            .into_iter()
            .filter(|found| {
                found.row
                    && (!document.legacy || keys::LEGACY.contains(&found.member().name.as_str()))
            })
        {
            let path: Vec<_> = found
                .chain
                .iter()
                .map(|member| member.name.as_str())
                .collect();
            let id = keys::setting_item_id(document.key, &path);
            let Some(setting) = settings.get(id.as_str()) else {
                continue;
            };
            let node = &found.member().value;
            let reason = if !setting.only_in.is_empty() {
                Some(SettingExclusion::Scope {
                    allowed: setting.only_in.clone(),
                })
            } else if setting.trust != SettingTrust::Satisfied {
                Some(SettingExclusion::Trust {
                    state: setting.trust,
                })
            } else {
                effective.exclusion(*document, &path, node)
            };
            if let Some(reason) = reason {
                not_counted.push(ExcludedSetting { item: id, reason });
                continue;
            }
            if let Some(index) = rows.get(&path) {
                merged[*index].all.push(id);
                continue;
            }
            // When a higher layer replaces an object with a scalar or vice versa, a key with a row
            // in the original file may no longer have a corresponding effective row.
            let chosen = effective.get(&path).and_then(|value| {
                let winner = keys::setting_item_id(value.document.key, &path);
                settings
                    .contains_key(winner.as_str())
                    .then_some((winner, value))
            });
            let Some((winner, value)) = chosen else {
                not_counted.push(ExcludedSetting {
                    item: id,
                    reason: SettingExclusion::SourceNotSelected,
                });
                continue;
            };
            let Some(shown) = resolved::shown(value, b) else {
                continue;
            };
            rows.insert(path, merged.len());
            merged.push(MergedKey {
                key: found.shown(&read.mask),
                winner,
                all: vec![id],
                how: if value.original {
                    MergeHow::Wins
                } else {
                    MergeHow::Combined
                },
                value: Some(shown),
            });
        }
    }
    let mut sources: Vec<_> = files.documents.iter().chain(&own.documents).collect();
    for source in &sources {
        if !source.selected {
            not_counted.extend(
                kind.items
                    .iter()
                    .filter(|item| item.file == source.file)
                    .map(|item| ExcludedSetting {
                        item: item.id.clone(),
                        reason: SettingExclusion::SourceNotSelected,
                    }),
            );
        }
    }
    sources.sort_by_key(|file| {
        (
            crate::tools::claude::settings::rules::rank(file.source),
            file.managed,
            std::cmp::Reverse(file.order),
        )
    });
    // The user can still view the original file for an unselected managed source. That source
    // doesn't make the selected value unknown.
    let unresolved: Vec<_> = sources
        .iter()
        .filter(|source| source.unresolved(b))
        .map(|source| source.file.clone())
        .collect();
    let layered: Vec<_> = sources
        .into_iter()
        .map(|file| LayeredFile {
            file: file.file.clone(),
            source: file.source,
        })
        .collect();
    let apart: Vec<_> = kind
        .files
        .iter()
        .filter(|file| !layered.iter().any(|layer| layer.file == **file))
        .cloned()
        .collect();
    let count = if unresolved.is_empty() {
        crate::format::position::count(merged.len())
    } else {
        0
    };
    ProjectSettings {
        unresolved,
        layered,
        apart,
        merged,
        not_counted,
        count,
    }
}
