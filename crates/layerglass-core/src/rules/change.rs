//! Identifies what changed on screen between reads, which items and files should flash, and which
//! files the notice at the bottom should mention. Only the displayed setup and its projects count.
//! New or removed setups and projects don't count as changes. The page shows them or navigates away
//! from them.
//!
//! Item comparisons ignore line numbers because tools can move lines when rewriting files. An
//! item's own file and the files it runs or imports count only if their contents change. Large
//! files containing items, such as `settings.json`, count only through their items. When a tool
//! rewrites its own records, such as `.claude.json` or plugin installation records, an unchanged
//! listing triggers neither a flash nor a notice. A file becoming malformed or valid again always
//! triggers a notice.

use std::collections::{BTreeSet, HashMap, HashSet};

use serde_json::Value;

use super::shown_setup;
use crate::model::{FileMeta, Item, Kind, Report, ReportChange, SetupFile, ShownSetup};

/// The kinds and files read for a setup or project.
struct Listing<'a> {
    /// Items grouped by kind. Each kind also lists files displayed on their own cards.
    kinds: &'a [Kind],
    files: &'a [SetupFile],
}

impl Listing<'_> {
    /// Returns all items.
    fn items(&self) -> impl Iterator<Item = &Item> {
        self.kinds.iter().flat_map(|kind| &kind.items)
    }

    /// Returns files shown as whole cards, such as settings files that appear even when they
    /// contain no keys.
    fn cards(&self) -> HashSet<&str> {
        self.kinds
            .iter()
            .flat_map(|kind| kind.files.iter().map(String::as_str))
            .collect()
    }
}

/// Compares the last report delivered to the window (`before`) with the latest report (`after`).
/// `shown` identifies the setup displayed for each tool.
pub fn report_change(before: &Report, after: &Report, shown: &[ShownSetup]) -> ReportChange {
    // If the same scan arrives twice in a row, the interface already has this report.
    if std::ptr::eq(before, after) {
        return ReportChange::default();
    }
    let was: HashMap<&str, &FileMeta> = before.files.iter().map(|f| (f.id.as_str(), f)).collect();
    let now: HashMap<&str, &FileMeta> = after.files.iter().map(|f| (f.id.as_str(), f)).collect();
    let mut flash = BTreeSet::new();
    let mut changed = BTreeSet::new();
    for tool in &after.tools {
        let Some(setup) = shown_setup(tool, shown) else {
            continue;
        };
        // Find the same setup in the previous read. If it wasn't there, there's no change to
        // report.
        let Some(old_setup) = before
            .tools
            .iter()
            .find(|t| t.id == tool.id)
            .and_then(|t| t.setups.iter().find(|s| s.id == setup.id))
        else {
            continue;
        };
        let mut pairs = vec![(
            Listing {
                kinds: &old_setup.kinds,
                files: &old_setup.files,
            },
            Listing {
                kinds: &setup.kinds,
                files: &setup.files,
            },
        )];
        // Projects can move between scans. Match them by stable ID to avoid scanning the old list
        // again for each project.
        let previous: HashMap<_, _> = old_setup
            .projects
            .iter()
            .map(|p| (p.id.as_str(), p))
            .collect();
        for project in &setup.projects {
            if let Some(old) = previous.get(project.id.as_str()) {
                pairs.push((
                    Listing {
                        kinds: &old.kinds,
                        files: &old.files,
                    },
                    Listing {
                        kinds: &project.kinds,
                        files: &project.files,
                    },
                ));
            }
        }
        for (old, new) in &pairs {
            let (flash_here, changed_here) = compare(old, new, &was, &now);
            flash.extend(flash_here);
            changed.extend(changed_here);
        }
    }
    // Use the previous read to identify files that have since been deleted.
    let mut named: Vec<FileMeta> = changed
        .iter()
        .filter_map(|id| now.get(id.as_str()).or_else(|| was.get(id.as_str())))
        .map(|file| (*file).clone())
        .collect();
    named.sort_by(|a, b| a.path.cmp(&b.path));
    ReportChange {
        flash: flash.into_iter().collect(),
        named,
    }
}

/// Compares two reads of the same setup or project. Returns the items and files to flash and the
/// files to mention in the notice. `was` and `now` look up file information by ID for the two
/// reads.
fn compare(
    before: &Listing,
    after: &Listing,
    was: &HashMap<&str, &FileMeta>,
    now: &HashMap<&str, &FileMeta>,
) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut flash = BTreeSet::new();
    let mut changed = BTreeSet::new();
    let old_items: HashMap<&str, &Item> = before.items().map(|i| (i.id.as_str(), i)).collect();
    let new_ids: HashSet<&str> = after.items().map(|i| i.id.as_str()).collect();
    // Flash new items and items whose appearance changed. Mention their files in the notice.
    for item in after.items() {
        if old_items
            .get(item.id.as_str())
            .is_some_and(|old| shown_alike(old, item))
        {
            continue;
        }
        flash.insert(item.id.clone());
        changed.insert(item.file.clone());
    }
    // A missing item can't flash. Mention only its former file in the notice.
    for (id, item) in &old_items {
        if !new_ids.contains(id) {
            changed.insert(item.file.clone());
        }
    }
    // Report when a file with its own card appears or disappears, even if it contains no keys.
    let (old_cards, new_cards) = (before.cards(), after.cards());
    for id in old_cards.symmetric_difference(&new_cards) {
        changed.insert((*id).to_owned());
    }
    // Always report when a file becomes malformed or valid again. Report content changes only if
    // the file appears in full or an item runs or imports it.
    let whole = files_shown_whole(after);
    for setup_file in after.files {
        let id = setup_file.file.as_str();
        let (Some(file), Some(old)) = (now.get(id), was.get(id)) else {
            continue;
        };
        let broke_or_mended = old.error != file.error;
        if broke_or_mended || (old.revision != file.revision && whole.contains(id)) {
            changed.insert(id.to_owned());
        }
    }
    // If an item represents an entire file, flash the item when the file changes.
    for item in after.items() {
        if item.represents_file() && changed.contains(&item.file) {
            flash.insert(item.id.clone());
        }
    }
    flash.extend(changed.iter().cloned());
    (flash, changed)
}

/// Returns files displayed in full and files that items run or import. Users can see changes to
/// their contents. Large files that contain items, such as `settings.json`, count only through
/// their items and are excluded here. The same applies to records the tool rewrites itself.
fn files_shown_whole(listing: &Listing) -> HashSet<String> {
    // Count files with their own cards and files containing items only through their items.
    let mut inside: HashSet<&str> = listing.cards();
    let mut whole: HashSet<String> = HashSet::new();
    for item in listing.items() {
        if item.represents_file() {
            whole.insert(item.file.clone());
        } else {
            inside.insert(item.file.as_str());
        }
        for used in item.uses() {
            if let Some(file) = &used.file {
                whole.insert(file.clone());
            }
        }
    }
    whole.retain(|id| !inside.contains(id.as_str()));
    whole
}

/// Checks whether two items look the same on screen, ignoring line numbers and the indices of
/// masked secrets within the file. A tool can move lines when rewriting a file. Adding a secret
/// near the start shifts every subsequent secret's index by one without changing the masks on
/// screen. Compares the items as JSON trees after removing fields named `line`, `lines`, and
/// `secret`. This also covers any such fields added to the model later. Treats the items as
/// different if JSON conversion fails.
fn shown_alike(a: &Item, b: &Item) -> bool {
    // A save usually changes only a few items, so identical items can skip the rest of the
    // comparison.
    if a == b {
        return true;
    }
    match (serde_json::to_value(a), serde_json::to_value(b)) {
        (Ok(mut a), Ok(mut b)) => {
            drop_positions(&mut a);
            drop_positions(&mut b);
            a == b
        }
        _ => false,
    }
}

/// Removes fields named `line`, `lines`, and `secret` at every level of a JSON tree. They describe
/// positions in the file rather than appearance on screen. When a value becomes a secret or stops
/// being one, its text also switches between the mask and the original. Removing `secret` therefore
/// preserves that change.
fn drop_positions(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            fields.remove("line");
            fields.remove("lines");
            fields.remove("secret");
            for field in fields.values_mut() {
                drop_positions(field);
            }
        }
        Value::Array(list) => {
            for element in list {
                drop_positions(element);
            }
        }
        _ => {}
    }
}
