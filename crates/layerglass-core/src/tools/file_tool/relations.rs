//! Converts file relationships computed by the rules into links between items that override, import
//! or merge with one another. The rules record the winning file only on the lower-priority side.
//! Adding reverse links lets users navigate from either item's details to the other.
use crate::model::declaration::{Category, Reason, Relation, RelationKind, State};
use crate::model::ids;
use crate::sources::{Fact, Inventory};
use std::borrow::Cow;
use std::collections::HashMap;

/// A declaration's location, given by its file ID and position within the file.
type Place = (usize, usize);

/// A relationship awaiting conversion to IDs.
struct Link {
    kind: RelationKind,
    file: usize,
    /// The other declaration's position in its file. Absent when the link identifies only the file.
    slot: Option<usize>,
}

/// All declarations and relationships to list for one discovery pass.
pub(super) struct Declared<'a> {
    /// Declarations for each file in file registration order.
    pub facts: Vec<Cow<'a, [Fact]>>,
    /// Each declaration's position among those that share its file, manifest and name.
    nth: Vec<Vec<usize>>,
    /// Relationships for each declaration, with explicit ones first.
    links: HashMap<Place, Vec<Link>>,
}

/// The declarations to list for one file. Without individual decisions, the file itself counts as a
/// declaration unless marked `quiet`. Finding a file establishes only that a declaration exists.
/// Only a loading check by the rules can establish that it takes effect.
fn stated(catalog: &Inventory, n: usize) -> Cow<'_, [Fact]> {
    let file = &catalog.files[n];
    if !file.facts.is_empty() {
        return Cow::Borrowed(&file.facts);
    }
    if file.quiet && file.problem.is_none() {
        return Cow::Borrowed(&[]);
    }
    let (state, reason) = if file.problem.is_some() {
        (State::Unconfirmed, Reason::IncompleteSource)
    } else if file.shadowed_by.is_some() {
        (State::Overridden, Reason::HigherPriority)
    } else {
        (State::Declared, Reason::LoadingNotChecked)
    };
    let mut fact = Fact::new(file.kind, "", state, reason, None);
    fact.key = catalog.entry_name(n);
    Cow::Owned(vec![fact])
}

/// Counts preceding declarations of the same category and name listed by the same manifest of the
/// same plugin.
fn repeats(facts: &[Fact]) -> Vec<usize> {
    let mut seen = HashMap::new();
    facts
        .iter()
        .map(|fact| {
            let same = (
                fact.kind.key(),
                fact.key.as_str(),
                fact.listed_by,
                fact.owner,
            );
            let count: &mut usize = seen.entry(same).or_default();
            *count += 1;
            *count - 1
        })
        .collect()
}

impl<'a> Declared<'a> {
    /// Converts the relationships recorded on each declaration first, then adds reverse links on
    /// the other side.
    pub(super) fn new(catalog: &'a Inventory) -> Self {
        let facts: Vec<_> = (0..catalog.files.len())
            .map(|n| stated(catalog, n))
            .collect();
        let nth = facts.iter().map(|own| repeats(own)).collect();
        let paths: HashMap<&str, usize> = catalog
            .files
            .iter()
            .enumerate()
            .rev()
            .map(|(n, file)| (file.path.as_str(), n))
            .collect();
        let find = |path: &Option<String>| paths.get(path.as_deref()?).copied();
        let mut links: HashMap<Place, Vec<Link>> = HashMap::new();
        for (n, file) in catalog.files.iter().enumerate() {
            for (slot, fact) in facts[n].iter().enumerate() {
                let own = links.entry((n, slot)).or_default();
                let direct = fact.related.map(|i| i as usize);
                if let Some(target) = direct.or_else(|| find(&file.shadowed_by)) {
                    // If the rules don't identify a specific declaration, look for the same name in
                    // the other file and prefer the same plugin. Another declaration in the same
                    // file may also share the name. All hooks for an event run without competing,
                    // so link only to the file.
                    let named = |i: usize, other: &Fact| {
                        fact.kind != Category::Hooks
                            && (target, i) != (n, slot)
                            && (other.kind, &other.key) == (fact.kind, &fact.key)
                    };
                    let others = || facts[target].iter().enumerate();
                    // The same content found through another path can have a different name. If the
                    // other file has just one declaration in this category, use it.
                    let sole = || {
                        let mut alike = others().filter(|(_, other)| other.kind == fact.kind);
                        let first = alike.next().map(|(i, _)| i);
                        let alone = fact.state == State::Overridden && target != n;
                        first.filter(|_| alone && alike.next().is_none())
                    };
                    let twin = fact.twin.map(|i| i as usize).or_else(|| {
                        others()
                            .position(|(i, other)| named(i, other) && other.owner == fact.owner)
                            .or_else(|| others().position(|(i, other)| named(i, other)))
                            .or_else(sole)
                    });
                    own.push(Link {
                        kind: fact.relation(twin.is_some()),
                        file: target,
                        slot: twin,
                    });
                }
                let importer = fact.listed_by.or(fact.raised_by).map(|i| i as usize);
                if let Some(source) = importer.or_else(|| find(&file.declared_by)) {
                    own.push(Link {
                        kind: RelationKind::ImportedBy,
                        file: source,
                        slot: None,
                    });
                }
            }
        }
        let mut declared = Self { facts, nth, links };
        declared.mirror();
        declared
    }

    /// Adds the reverse relationship unless the other side already explicitly links to this
    /// declaration.
    fn mirror(&mut self) {
        let mut back: Vec<(Place, Link)> = Vec::new();
        for (&(file, slot), links) in &self.links {
            for link in links {
                let kind = match link.kind {
                    RelationKind::OverriddenBy => RelationKind::Overrides,
                    RelationKind::MergedWith => RelationKind::MergedWith,
                    RelationKind::SameName => RelationKind::SameName,
                    _ => continue,
                };
                let Some(other) = link.slot else { continue };
                let slot = Some(slot);
                back.push(((link.file, other), Link { kind, file, slot }));
            }
        }
        // Hash table iteration order varies. Sort by source to keep the report stable.
        back.sort_by_key(|(at, link)| (*at, link.file, link.slot));
        for (at, link) in back {
            let own = self.links.entry(at).or_default();
            let known = |have: &Link| (have.file, have.slot) == (link.file, link.slot);
            if !own.iter().any(known) {
                own.push(link);
            }
        }
    }

    /// Converts all relationships for a declaration to report IDs. `files` holds each file's ID in
    /// the report.
    pub(super) fn relations(&self, file: usize, slot: usize, files: &[String]) -> Vec<Relation> {
        self.links
            .get(&(file, slot))
            .into_iter()
            .flatten()
            .map(|link| Relation {
                kind: link.kind,
                file: files[link.file].clone(),
                item: link.slot.map(|slot| self.item_id(link.file, slot, files)),
            })
            .collect()
    }

    /// Derives the item ID from the file, category, name, listing manifest, owning plugin and
    /// position among declarations with the same name. Adding or removing unrelated declarations in
    /// the file leaves the ID unchanged.
    pub(super) fn item_id(&self, file: usize, slot: usize, files: &[String]) -> String {
        let fact = &self.facts[file][slot];
        let nth = self.nth[file][slot].to_string();
        let mut parts = vec![files[file].as_str(), fact.kind.key(), &fact.key, &nth];
        let sources = [fact.listed_by, fact.owner].into_iter().flatten();
        parts.extend(sources.map(|source| files[source as usize].as_str()));
        ids::id('i', &parts)
    }
}
