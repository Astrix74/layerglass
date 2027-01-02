//! Orders CLAUDE.md and AGENTS.md files for the project page. Startup files come before on-demand
//! files. Only top-level startup files get numbers. Each import follows its importer in traversal
//! order but can appear in a different group. The documented order is managed instructions,
//! personal CLAUDE.md, personal rules, project and local CLAUDE.md, project rules, then auto
//! memory. See "How CLAUDE.md files load" in the Claude Code documentation at
//! <https://code.claude.com/docs/en/memory> and "How Codex discovers guidance" in the Codex
//! documentation at <https://learn.chatgpt.com/docs/agent-configuration/agents-md>.
//! `KindSections.readOrder` displays startup, on-demand, and inactive entries.

use std::collections::{HashMap, HashSet};

use crate::model::{Detail, Group, Item, Kind, ReadOrder, ReadSlot, Source};

/// Returns the ID of the item that imports this file, or `None` if the file isn't imported.
fn parent(item: &Item) -> Option<&str> {
    match &item.detail {
        Detail::Memory(memory) => memory.parent.as_deref(),
        _ => None,
    }
}

/// Returns the file's loading stage. Lower numbers load first, starting with the broadest scope.
fn stage(item: &Item) -> u8 {
    let rule = item.group == Group::Rules;
    match item.source {
        Source::Managed => 0,
        Source::User if rule => 2,
        Source::User => 1,
        Source::AutoMemory => 5,
        Source::Project | Source::Local | Source::Plugin | Source::Synced if rule => 4,
        Source::Project | Source::Local | Source::Plugin | Source::Synced => 3,
    }
}

/// Returns the load order for `kind`. All three lists are empty if there are no items.
pub fn read_order(kind: &Kind) -> ReadOrder {
    let items = &kind.items;
    let ids: HashSet<&str> = items.iter().map(|i| i.id.as_str()).collect();
    // A file is at the top level if no other file of this kind imports it.
    let is_top = |item: &Item| parent(item).is_none_or(|p| !ids.contains(p));
    // Sort top-level files by stage. The stable `sort_by_key` preserves the original order within
    // each stage.
    let mut tops: Vec<&Item> = items.iter().filter(|i| is_top(i)).collect();
    tops.sort_by_key(|i| stage(i));
    // Index children in discovery order so expanding a node doesn't require walking all
    // instructions again.
    let mut children: HashMap<&str, Vec<&Item>> = HashMap::new();
    for item in items {
        if let Some(id) = parent(item) {
            children.entry(id).or_default().push(item);
        }
    }
    let mut out = ReadOrder::default();
    let mut number = 0;
    for top in tops {
        // Put each file's imports immediately after it, following imports recursively.
        let mut chain = Vec::new();
        with_imports(top, &children, &mut chain, &mut HashSet::new());
        for (at, item) in chain.into_iter().enumerate() {
            if matches!(&item.detail, Detail::Memory(memory) if memory.off.is_some()) {
                out.idle.push(item.id.clone());
            // Check the file's own effective entry point. A longer startup chain can reach the
            // parent but exceed the import limit for the child.
            } else if matches!(&item.detail, Detail::Memory(memory) if memory.on_demand) {
                out.later.push(item.id.clone());
            } else {
                // Number only top-level files. Imports stay unnumbered.
                let numbered = at == 0;
                if numbered {
                    number += 1;
                }
                out.now.push(ReadSlot {
                    item: item.id.clone(),
                    number: numbered.then_some(number),
                });
            }
        }
    }
    out
}

/// Appends `item` and its imports to `chain`, following imports recursively in their original
/// order. `seen` tracks visited items so a cycle is traversed only once.
fn with_imports<'a>(
    item: &'a Item,
    children: &HashMap<&str, Vec<&'a Item>>,
    chain: &mut Vec<&'a Item>,
    seen: &mut HashSet<&'a str>,
) {
    if !seen.insert(item.id.as_str()) {
        return;
    }
    chain.push(item);
    for child in children.get(item.id.as_str()).into_iter().flatten() {
        with_imports(child, children, chain, seen);
    }
}

#[cfg(test)]
#[path = "../../tests/unit/rules/read_order.rs"]
mod tests;
