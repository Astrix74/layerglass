//! Internal Gateway hooks. Each hook is a directory with a `HOOK.md` file and a handler. Hooks come
//! from extra directories, plugins, the configuration directory, and the Gateway workspace. They're
//! off by default and must be enabled in `hooks.internal`. Workspace hooks must be enabled
//! individually and can't replace hooks of the same name from other sources.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/hooks/workspace.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/hooks/policy.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/hooks/configured.ts>
use super::header::{self, Header, Reading};
use super::includes::Config;
use super::merged::Node;
use super::plugins::{Plugin, Verdict};
use super::skills::limit_by;
use crate::fs::{disk, paths};
use crate::model::declaration::{Category, HookContent, Reason, Scope, State};
use crate::sources::{
    Discovery, Fact, TreeRules,
    declarations::{Origin, described},
    tree::Package,
};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

const HOOK: &str = "HOOK.md";

/// Handler filenames in search order. The first match wins.
const HANDLERS: [&str; 4] = ["handler.ts", "handler.js", "index.ts", "index.js"];

/// Hooks bundled with OpenClaw.
/// <https://github.com/openclaw/openclaw/tree/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/hooks/bundled>
const BUILT_IN: [&str; 5] = [
    "boot-md",
    "bootstrap-extra-files",
    "command-logger",
    "compaction-notifier",
    "session-memory",
];

/// The hooks selected by `hooks.internal`.
pub(super) struct Selection {
    /// The configuration that disables all hooks.
    closed: Option<usize>,
    /// Allows hooks outside the workspace to load without being named individually.
    open: bool,
    /// Hooks explicitly enabled by name.
    named: HashSet<String>,
    /// Hooks explicitly disabled by name and the configurations that disable them.
    off: Vec<(String, usize)>,
}

impl Selection {
    /// Reads the hook switches from the configuration.
    pub(super) fn new(root: &Node) -> Self {
        let internal = root.at(&["hooks", "internal"]);
        let get = |path: &[&str]| internal.and_then(|internal| internal.at(path));
        let switch = get(&["enabled"]);
        let mut named = HashSet::new();
        let mut off = Vec::new();
        for (name, entry) in get(&["entries"]).into_iter().flat_map(Node::members) {
            match entry.get("enabled").filter(|on| on.switch() == Some(false)) {
                Some(on) => off.push((name.trim().to_owned(), on.place.file)),
                None => {
                    named.insert(name.trim().to_owned());
                }
            }
        }
        let extra = get(&["load", "extraDirs"]).is_some_and(|dirs| dirs.texts().next().is_some());
        let on = switch.and_then(Node::switch);
        Self {
            closed: switch
                .filter(|_| on == Some(false))
                .map(|switch| switch.place.file),
            open: extra || on == Some(true) && named.is_empty() && off.is_empty(),
            named,
            off,
        }
    }

    /// Checks whether a built-in hook loads. If it doesn't, identifies the configuration that
    /// disables it or returns no file if the switch is absent.
    pub(super) fn built_in(&self, name: &str) -> Result<(), Option<usize>> {
        if let Some(file) = self.closed.or_else(|| self.switched_off(&[name])) {
            return Err(Some(file));
        }
        if self.open || self.named.contains(name) {
            Ok(())
        } else {
            Err(None)
        }
    }

    /// The configuration that explicitly disables one of these names.
    fn switched_off(&self, names: &[&str]) -> Option<usize> {
        let mut off = self.off.iter();
        off.find(|(name, _)| names.contains(&name.as_str()))
            .map(|(_, file)| *file)
    }
}

/// The hook's source determines which switches apply and which hook takes precedence when names
/// match.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Source {
    /// An extra directory or the configuration directory.
    Shared,
    Plugin(usize),
    Workspace,
}

/// A hook's description file.
struct Entry {
    file: usize,
    source: Source,
    /// The number of directory levels below the source. Zero if the source itself is a hook.
    depth: usize,
}

/// All registered hooks in load order.
#[derive(Default)]
pub(super) struct Hooks {
    entries: Vec<Entry>,
}

impl Hooks {
    /// Registers one source at the current level. Only an extra directory can itself be a hook, in
    /// which case `dir` is empty.
    pub(super) fn collect(&mut self, scan: &mut Discovery<'_>, dir: &str, source: Source) {
        // A hook package lists its hooks in `package.json`, often under an extra `hooks` directory.
        const DEPTH: usize = 3;
        let root = scan.root.join(dir);
        let first = scan.catalog.files.len();
        let itself = dir.is_empty() && source == Source::Shared;
        let accepts: fn(&Path, usize) -> bool = if itself {
            |_, _| true
        } else {
            |_, depth| depth > 0
        };
        let rules = TreeRules {
            accepts,
            max_depth: Some(DEPTH),
            hidden: false,
            package: Some(Package {
                marker: HOOK,
                descend: |_, _| false,
            }),
            ..TreeRules::new(&[HOOK])
        };
        scan.tree(dir, Category::Hooks, rules);
        for file in first..scan.catalog.files.len() {
            let path = &scan.catalog.paths[file];
            let local = path.strip_prefix(&root).unwrap_or(path);
            self.entries.push(Entry {
                file,
                source,
                depth: local.components().count().saturating_sub(1),
            });
        }
    }

    /// Expands `hooks.internal.load.extraDirs`.
    pub(super) fn extra(&mut self, scan: &mut Discovery<'_>, config: &Config, state: &Path) {
        let path = ["hooks", "internal", "load", "extraDirs"];
        super::folders::each(scan, config, &path, state, |scan, _, dir| {
            scan.layer(Scope::Configured, dir);
            self.collect(scan, "", Source::Shared);
        });
    }

    /// Registers a hook directory for plugin `n`. Each subdirectory is a hook.
    pub(super) fn plugin(&mut self, scan: &mut Discovery<'_>, n: usize, dir: &str) {
        self.collect(scan, dir, Source::Plugin(n));
    }
}

/// Evaluates each hook, then compares hooks with the same name.
pub(super) fn apply(
    scan: &mut Discovery<'_>,
    hooks: Hooks,
    plugins: &[Plugin],
    config: &Config,
    selection: &Selection,
) {
    let mut groups: BTreeMap<String, Vec<(Source, Origin)>> = BTreeMap::new();
    for entry in hooks.entries {
        let closed = match entry.source {
            Source::Plugin(n) => plugins[n].closed,
            _ => None,
        };
        let Some((name, at)) = judge(scan, &entry, closed, config, selection) else {
            continue;
        };
        if let Some((state, reason, related)) = closed {
            // Skip hooks from disabled plugins when comparing names.
            scan.fact(at).set(state, reason, related);
            continue;
        }
        groups.entry(name).or_default().push((entry.source, at));
    }
    for (name, group) in groups {
        let from = |wanted: fn(Source) -> bool| -> Vec<Origin> {
            let found = group.iter().filter(|(source, _)| wanted(*source));
            found.map(|(_, at)| *at).collect()
        };
        // Plugin hooks rank below hooks from extra directories and the configuration directory. The
        // first plugin found takes precedence, so place plugins first in reverse order.
        let mut shared = from(|source| matches!(source, Source::Plugin(_)));
        shared.reverse();
        shared.extend(from(|source| source == Source::Shared));
        // Workspace hooks can't replace hooks of the same name from other sources.
        let inner = from(|source| source == Source::Workspace);
        adopt(scan, &shared);
        if let Some(winner) = shared.last() {
            for &at in &inner {
                scan.fact(at)
                    .set(State::Overridden, Reason::HigherPriority, Some(winner.file));
            }
        } else if BUILT_IN.contains(&name.as_str()) {
            for &at in &inner {
                scan.fact(at)
                    .set(State::Overridden, Reason::BuiltInFirst, None);
            }
        } else {
            adopt(scan, &inner);
        }
    }
}

/// Uses only the last hook with a given name. If it's disabled, none of the others load either.
fn adopt(scan: &mut Discovery<'_>, group: &[Origin]) {
    let Some((winner, lower)) = group.split_last() else {
        return;
    };
    for &at in lower {
        if !scan.same_file(at.file, winner.file) {
            scan.fact(at)
                .set(State::Overridden, Reason::HigherPriority, Some(winner.file));
        }
    }
}

/// Registers a hook and returns its name and location. Returns nothing for hooks excluded from name
/// comparisons. `closed` holds the result when the parent plugin is unavailable.
fn judge(
    scan: &mut Discovery<'_>,
    entry: &Entry,
    closed: Option<Verdict>,
    config: &Config,
    selection: &Selection,
) -> Option<(String, Origin)> {
    let file = entry.file;
    if scan.catalog.files[file].problem.is_some() {
        scan.incomplete_source(file);
        return None;
    }
    let path = scan.catalog.paths[file].clone();
    let folder = path.parent()?;
    let shown = folder.file_name()?.to_string_lossy().into_owned();
    let record = |scan: &mut Discovery<'_>, state, reason, line| {
        let fact = Fact::new(Category::Hooks, &shown, state, reason, line);
        scan.record(file, fact);
        None
    };
    // Skip hook directories that are symbolic links. The source itself can be a symbolic link.
    let linked = entry.depth > 0 && disk::is_link(folder);
    let escaped = scan.catalog.registry[file].as_ref().is_some_and(|reg| {
        let real = paths::real_dir(folder);
        real.is_none_or(|real| !reg.stamp.real.starts_with(real))
    });
    if linked || escaped {
        return record(scan, State::Disabled, Reason::LinkNotLoaded, None);
    }
    if entry.depth > 1 {
        // Deeper hooks load only if their package lists them.
        let unknown = (State::Declared, Reason::LoadingNotChecked, None);
        let (state, reason, related) = closed.unwrap_or(unknown);
        let mut fact = Fact::new(Category::Hooks, &shown, state, reason, None);
        fact.related = related.map(|file| file as u32);
        scan.record(file, fact);
        return None;
    }
    let header = match header::read(scan, file) {
        Reading::Read(header) => header,
        Reading::Invalid(line) => {
            return record(scan, State::Invalid, Reason::InvalidDeclaration, Some(line));
        }
        Reading::Unclear => {
            scan.catalog.incomplete = true;
            return record(scan, State::Unconfirmed, Reason::IncompleteSource, None);
        }
    };
    let handler = paths::real_dir(folder).and_then(|dir| {
        HANDLERS.into_iter().find(|name| {
            paths::real_file(&folder.join(name)).is_some_and(|file| file.starts_with(&dir))
        })
    });
    let events = header.names("events");
    let (name, line) = match &header.name {
        Some((name, line)) => (name.clone(), Some(*line)),
        None => (shown.clone(), None),
    };
    let key = header.text("hookKey").unwrap_or(&name).to_owned();
    let mut fact = Fact::new(
        Category::Hooks,
        &name,
        State::Selected,
        Reason::DeclaredHere,
        line,
    );
    fact.description = header.description.as_deref().and_then(described);
    fact.hook = Some(Box::new(HookContent {
        event: crate::redact::mask(&events.join(", ")),
        handler: "module".into(),
        runs: handler.unwrap_or_default().into(),
        matcher: None,
        requirements: header.hook_requirements(),
    }));
    if handler.is_none() || events.is_empty() {
        // The hook lacks a handler or doesn't specify which events trigger it.
        fact.set(State::Invalid, Reason::InvalidDeclaration, None);
        scan.record(file, fact);
        return None;
    }
    decide(&mut fact, entry, &header, [&name, &key], config, selection);
    Some((name, scan.record(file, fact)?))
}

/// Records the result based on the switches and runtime requirements.
fn decide(
    fact: &mut Fact,
    entry: &Entry,
    header: &Header,
    names: [&str; 2],
    config: &Config,
    selection: &Selection,
) {
    let own = config.root.at(&["hooks", "internal", "entries", names[1]]);
    let opened = own
        .and_then(|own| own.get("enabled"))
        .and_then(Node::switch)
        == Some(true);
    // The plugin's switch controls its hooks. When all hooks load, individual hook switches have no
    // effect on plugin hooks.
    let provided = matches!(entry.source, Source::Plugin(_)) && selection.open;
    let off = selection.switched_off(&names).filter(|_| !provided);
    if let Some(file) = selection.closed.or(off) {
        fact.set(State::Disabled, Reason::SwitchedOff, Some(file));
    } else if entry.source == Source::Workspace && !opened {
        fact.set(State::Disabled, Reason::SwitchedOff, config.file);
    } else if selection.open || names.iter().any(|name| selection.named.contains(*name)) {
        // The default hook requirements also include the workspace directory.
        // <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/hooks/config.ts#L10-L14>
        limit_by(
            fact,
            header.condition(
                &config.root,
                own,
                &[
                    "browser.enabled",
                    "browser.evaluateEnabled",
                    "workspace.dir",
                ],
            ),
            config,
        );
    } else {
        // Hooks installed with `openclaw hooks install` are recorded in the database and load even
        // if not named explicitly.
        fact.set(State::Unconfirmed, Reason::RuntimeRequired, None);
    }
}
