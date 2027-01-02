//! Expands `skills.json`, `rules.json`, `agents.json`, `plugins.json`, and `workflows.json`.
//! Manifests add content beyond the standard directories. Each item in `entries` points to a
//! directory or a single item. The `inherits` field references another manifest. Outside plugins,
//! `exclude` applies across sources of the same kind except CLI-only skills. The first three
//! manifest types can also appear in a plugin root, where they affect only that plugin. See
//! <https://antigravity.google/docs/customization-discovery/>.
mod entries;
mod places;

use super::filter::Filter;
use super::layers::{Project, Tier};
use super::sources::{Exclusion, Manifest, Sources};
use crate::model::declaration::{Category, Reason, Scope, State};
use crate::sources::{
    Discovery, Fact, MAX_DEPTH,
    declarations::described,
    json::Document,
    references::{MAX_INCLUDES, Watch},
};
use places::Refusal;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The plugin containing the manifest.
pub(super) struct Owner<'a> {
    /// The plugin's own manifest.
    pub file: usize,
    pub folder: &'a Path,
    pub scope: Scope,
    /// The status and reason when the plugin isn't enabled.
    pub closed: Option<(State, Reason)>,
}

/// Conditions and progress for expanding one manifest.
struct Walk<'a> {
    project: Option<&'a Project>,
    owner: Option<&'a Owner<'a>>,
    kind: Category,
    origin: Tier,
    source: usize,
    /// Manifests expanded separately. References from other manifests don't expand them again.
    standard: &'a [Manifest],
    /// The number of items that can still be processed.
    remaining: usize,
}

/// Expands the manifests selected by `kinds` in order and adds the listed content to `sources`.
pub(super) fn expand(
    scan: &mut Discovery<'_>,
    sources: &mut Sources,
    project: Option<&Project>,
    kinds: fn(Category) -> bool,
) {
    let (chosen, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut sources.manifests)
        .into_iter()
        .partition(|manifest| kinds(manifest.kind));
    each(scan, sources, project, &chosen, None);
    sources.manifests = rest;
}

/// Expands the manifests in a plugin's root directory.
pub(super) fn in_plugin(
    scan: &mut Discovery<'_>,
    sources: &mut Sources,
    project: Option<&Project>,
    manifests: &[Manifest],
    owner: &Owner<'_>,
) {
    each(scan, sources, project, manifests, Some(owner));
}

/// Expands one manifest at a time.
fn each(
    scan: &mut Discovery<'_>,
    sources: &mut Sources,
    project: Option<&Project>,
    manifests: &[Manifest],
    owner: Option<&Owner<'_>>,
) {
    for manifest in manifests {
        let mut walk = Walk {
            project,
            owner,
            kind: manifest.kind,
            origin: manifest.tier,
            source: manifest.source,
            standard: manifests,
            remaining: MAX_INCLUDES,
        };
        walk.read(scan, sources, manifest, &mut Vec::new(), &mut Vec::new());
    }
}

impl Walk<'_> {
    /// Reads one manifest. The `filters` come from referring manifests. The `chain` tracks
    /// manifests currently being expanded.
    fn read(
        &mut self,
        scan: &mut Discovery<'_>,
        sources: &mut Sources,
        manifest: &Manifest,
        filters: &mut Vec<Filter>,
        chain: &mut Vec<PathBuf>,
    ) {
        let index = manifest.file;
        let facts = &scan.catalog.files[index].facts;
        if scan.catalog.files[index].problem.is_some() {
            if facts.is_empty() {
                scan.incomplete_source(index);
            }
            return;
        }
        if facts.iter().any(|fact| fact.reason == Reason::Malformed) {
            return;
        }
        let Some(doc) = scan.json(index) else {
            return;
        };
        if let Some(list) = doc.data.get("exclude") {
            let (state, reason) = match Filter::parse(&serde_json::json!({ "exclude": list })) {
                Some(filter) => {
                    sources.excluded.push(Exclusion {
                        kind: self.kind,
                        filter,
                        file: index,
                        plugin: self.owner.map(|owner| owner.file),
                    });
                    (State::Selected, Reason::DeclaredHere)
                }
                None => (State::Invalid, Reason::InvalidDeclaration),
            };
            self.note(scan, &doc, manifest, "exclude", state, reason);
        }
        chain.push(scan.catalog.paths[index].clone());
        for field in ["entries", "inherits"] {
            let Some(value) = doc.data.get(field) else {
                continue;
            };
            let Some(items) = value.as_array() else {
                self.note(
                    scan,
                    &doc,
                    manifest,
                    field,
                    State::Invalid,
                    Reason::InvalidDeclaration,
                );
                continue;
            };
            for (n, item) in items.iter().enumerate() {
                if self.remaining == 0 {
                    scan.incomplete_source(index);
                    break;
                }
                self.remaining -= 1;
                let location = doc.at(&[field, &n.to_string()]);
                let written = item.get("path").and_then(Value::as_str);
                let mut fact = Fact::new(
                    self.kind,
                    field,
                    State::Selected,
                    Reason::DeclaredHere,
                    location,
                );
                // These three manifest types show only fields. The list uses paths to distinguish
                // repeated `entries` and `inherits` fields.
                if matches!(
                    self.kind,
                    Category::Skills | Category::Agents | Category::Plugins
                ) {
                    fact.value = written.and_then(described);
                }
                match (written.filter(|path| !path.is_empty()), Filter::parse(item)) {
                    (Some(written), Some(filter)) => {
                        filters.push(filter);
                        let found = if field == "entries" {
                            self.entry(scan, sources, manifest, written, filters)
                                .map(|()| None)
                        } else {
                            self.inherit(scan, sources, manifest, written, filters, chain)
                                .map(Some)
                        };
                        filters.pop();
                        match found {
                            Ok(None) => {}
                            Ok(Some(file)) => {
                                fact.set(State::Selected, Reason::ManifestFilter, Some(file));
                            }
                            Err((state, reason)) => {
                                scan.catalog.incomplete |=
                                    state == State::Unconfirmed && !self.stopped();
                                fact.set(state, reason, None);
                            }
                        }
                    }
                    _ => fact.set(State::Invalid, Reason::InvalidDeclaration, None),
                }
                self.record(scan, manifest, fact);
            }
        }
        chain.pop();
    }

    /// Registers a top-level manifest field.
    fn note(
        &self,
        scan: &mut Discovery<'_>,
        doc: &Document,
        manifest: &Manifest,
        field: &str,
        state: State,
        reason: Reason,
    ) {
        let location = doc.at(&[field]);
        let fact = Fact::new(self.kind, field, state, reason, location);
        self.record(scan, manifest, fact);
    }

    /// Whether the plugin containing this manifest is confirmed to be disabled.
    fn stopped(&self) -> bool {
        let closed = self.owner.and_then(|owner| owner.closed);
        closed.is_some_and(|(state, _)| state == State::Disabled)
    }

    /// Records each shared item once and keeps the winning plugin reference. Invalid results take
    /// priority over unconfirmed ones. Both outrank selected or declared items, which outrank
    /// disabled or overridden ones. A disabled plugin can't activate an item.
    fn record(&self, scan: &mut Discovery<'_>, manifest: &Manifest, mut fact: Fact) {
        let file = manifest.file;
        fact.raised_by = manifest.inherited_by.map(|list| list as u32);
        if let Some(owner) = self.owner
            && let Some((state, reason)) = owner.closed
            && (fact.state == State::Selected || fact.state == State::Unconfirmed && self.stopped())
        {
            fact.set(state, reason, Some(owner.file));
        }
        let weight = |state| match state {
            State::Disabled | State::Overridden => 0,
            State::Selected | State::Declared => 1,
            State::Unconfirmed => 2,
            State::Invalid => 3,
        };
        let known = scan.catalog.files[file]
            .facts
            .iter_mut()
            .find(|known| (known.kind, &known.key, &known.at) == (fact.kind, &fact.key, &fact.at));
        match known {
            Some(known) if weight(known.state) < weight(fact.state) => *known = fact,
            Some(_) => {}
            None => {
                scan.record(file, fact);
            }
        }
    }

    /// Resolves an `inherits` item and returns the referenced manifest's ID. Plugins can reference
    /// manifests of any name. Relative paths always start at the plugin root.
    fn inherit(
        &mut self,
        scan: &mut Discovery<'_>,
        sources: &mut Sources,
        manifest: &Manifest,
        written: &str,
        filters: &mut Vec<Filter>,
        chain: &mut Vec<PathBuf>,
    ) -> Result<usize, Refusal> {
        let relative = !written.starts_with('~') && !Path::new(written).is_absolute();
        if relative && self.owner.is_none() && !self.origin.in_project() {
            // Personal manifests can reference another manifest only by absolute path or with `~`.
            return Err((State::Invalid, Reason::InvalidDeclaration));
        }
        let (path, scope, base) = self.locate(scan, manifest, written)?;
        let named = self.owner.is_some()
            || path.file_name() == scan.catalog.paths[manifest.file].file_name();
        if !named || chain.contains(&path) || chain.len() >= MAX_DEPTH {
            return Err((State::Invalid, Reason::InvalidDeclaration));
        }
        scan.watch_dynamic(&path, &base, Watch::File);
        let known = scan.catalog.paths.iter().position(|known| *known == path);
        let file = known.unwrap_or(scan.catalog.files.len());
        let standard = |manifest: &Manifest| (manifest.file, manifest.kind) == (file, self.kind);
        if self.standard.iter().any(standard) {
            // Standard manifests of the same kind expand separately. Avoid registering their
            // content twice.
            return Ok(file);
        }
        if known.is_none() {
            scan.layer(scope, base);
            scan.register(path.clone(), self.kind, None);
            if scan.catalog.files.len() == file {
                return Err((State::Unconfirmed, Reason::IncompleteSource));
            }
            scan.declared_by(file, manifest.file);
        }
        let bases = match self.owner {
            Some(_) => manifest.bases.clone(),
            None => places::bases(&path, self.project),
        };
        let next = Manifest {
            file,
            kind: self.kind,
            tier: self.origin,
            bases,
            source: self.source,
            inherited_by: Some(manifest.file),
        };
        self.read(scan, sources, &next, filters, chain);
        Ok(file)
    }
}
