//! Skill sources, validity, switches, and precedence for duplicate names. Each agent sees shared
//! sources and its own workspace sources. The highest-priority skill with a given name wins even
//! when disabled. If agents differ, the result depends on which agent runs.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/skills/loading/workspace-skill-sources.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/skills/loading/skill-root-discovery.ts>
use super::agents::{Agent, Roster};
use super::header::{self, Condition, Reading};
use super::includes::Config;
use super::plugins::{Format, Plugin};
use crate::model::{
    ReferenceProblem,
    declaration::{Category, Reason, Scope, State},
};
use crate::sources::{
    Discovery, Fact, TreeRules,
    declarations::{Origin, described},
    tree::Package,
};
use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const SKILL: &str = "SKILL.md";

/// A `skills` directory inside a source doesn't count toward search depth. Skills inside it use the
/// source's full search depth.
const NESTED: &str = "skills";

const DEPTH: usize = 6;

/// Search depth for extra directories whose name isn't `skills`.
const SHALLOW: usize = 2;

/// Maximum entry file size. `skills.limits.maxSkillFileBytes` can override it.
const FILE_BYTES: u64 = 256_000;

/// Source priority. Later sources take precedence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Tier {
    /// Directory index in `skills.load.extraDirs`. Later entries take precedence.
    Extra(usize),
    /// Directory index within a plugin. The first directory found takes precedence.
    Plugin(Reverse<usize>),
    Managed,
    /// `~/.agents/skills`.
    Personal,
    /// The workspace's `.agents/skills` directory.
    Project,
    Workspace,
}

impl Tier {
    /// Checks whether a skill directory can be a symbolic link pointing outside its source by
    /// default. Other sources need permission from `skills.load.allowSymlinkTargets`.
    fn follows_links(self) -> bool {
        matches!(self, Self::Managed | Self::Personal)
    }
}

/// A skill file.
struct Entry {
    /// The first file ID in this search. Keeps counts separate by source.
    source: usize,
    file: usize,
    tier: Tier,
    /// Restricts the skill to agents in this workspace. Shared sources have no workspace
    /// restriction.
    workspace: Option<usize>,
    /// The plugin index, if a plugin supplies the skill.
    plugin: Option<usize>,
    /// Relative path within the source. For skills with the same name in one source, the later path
    /// takes precedence.
    order: String,
}

/// All registered skills.
#[derive(Default)]
pub(super) struct Skills {
    entries: Vec<Entry>,
    /// The number of registered plugin directories.
    roots: usize,
}

impl Skills {
    /// Registers one source at the current level. `dir` is relative to that level. An empty path
    /// means the level itself.
    pub(super) fn collect(
        &mut self,
        scan: &mut Discovery<'_>,
        dir: &str,
        tier: Tier,
        workspace: Option<usize>,
    ) {
        let rules = grouped(matches!(tier, Tier::Extra(_)), &scan.root.join(dir));
        self.register(scan, dir, rules, tier, (workspace, None));
    }

    /// Registers a skill directory for plugin `n`. Files registered since `first` belong to the
    /// same plugin and aren't registered again. For Agent Plugins bundles, checks only immediate
    /// skill subdirectories and skips symbolic links.
    pub(super) fn plugin(
        &mut self,
        scan: &mut Discovery<'_>,
        n: usize,
        plugin: &Plugin,
        dir: &str,
        first: usize,
    ) {
        let known: Vec<PathBuf> = scan.catalog.paths[first..].to_vec();
        let mut rules = grouped(true, &scan.root.join(dir));
        rules.known = &known;
        if plugin.format == Format::Agent {
            rules.max_depth = Some(1);
            rules.accepts = |_, depth| depth == 1;
            rules.follow_links = false;
        }
        let tier = Tier::Plugin(Reverse(self.roots));
        self.roots += 1;
        self.register(scan, dir, rules, tier, (plugin.workspace, Some(n)));
    }

    /// Searches one directory according to the rules. `owner` identifies the workspace that can see
    /// it and the plugin it belongs to.
    fn register(
        &mut self,
        scan: &mut Discovery<'_>,
        dir: &str,
        rules: TreeRules<'_>,
        tier: Tier,
        (workspace, plugin): (Option<usize>, Option<usize>),
    ) {
        let root = scan.root.join(dir);
        let first = scan.catalog.files.len();
        scan.tree(dir, Category::Skills, rules);
        for file in first..scan.catalog.files.len() {
            let path = &scan.catalog.paths[file];
            let local = path.strip_prefix(&root).unwrap_or(path);
            self.entries.push(Entry {
                source: first,
                file,
                tier,
                workspace,
                plugin,
                order: local
                    .parent()
                    .unwrap_or(local)
                    .to_string_lossy()
                    .into_owned(),
            });
        }
    }
}

/// Rules for searching a group of skill directories. `shallow` limits the search depth when the
/// source isn't named `skills`.
fn grouped(shallow: bool, root: &Path) -> TreeRules<'static> {
    let accepts: fn(&Path, usize) -> bool = if shallow && !root.ends_with(NESTED) {
        |path, depth| within(path, depth, SHALLOW)
    } else {
        |path, depth| within(path, depth, DEPTH)
    };
    TreeRules {
        hidden: false,
        max_depth: Some(DEPTH + 1),
        accepts,
        // Stop descending into subdirectories once the entry file is found.
        package: Some(Package {
            marker: SKILL,
            descend: |_, _| false,
        }),
        ..TreeRules::new(&[SKILL])
    }
}

/// Checks whether a file falls within the search depth. A `skills` directory inside the source
/// doesn't count as a level.
fn within(path: &Path, depth: usize, limit: usize) -> bool {
    // Going up `depth` levels from the file reaches the first directory below the source.
    let nested = path
        .ancestors()
        .nth(depth)
        .is_some_and(|dir| depth > 0 && dir.ends_with(NESTED));
    depth <= if nested { DEPTH + 1 } else { limit }
}

/// A skill eligible for comparison with others of the same name.
struct Skill {
    at: Origin,
    /// Index in [`Skills::entries`].
    entry: usize,
    /// The name matched against the agent's allow list.
    name: String,
}

/// The result for one skill and one agent.
#[derive(Clone, Copy)]
enum Outcome {
    Used,
    /// Overridden by a skill of the same name. Holds the overriding file's ID.
    Replaced(usize),
    /// Missing from the agent's allow list. Identifies the file that defines the list.
    Unlisted(usize),
}

/// Evaluates each skill, then compares skills for each agent. Excludes skills from disabled
/// plugins.
pub(super) fn apply(
    scan: &mut Discovery<'_>,
    skills: Skills,
    plugins: &[Plugin],
    roster: &Roster,
    config: &Config,
) {
    let mut found: Vec<Skill> = Vec::new();
    for (n, entry) in skills.entries.iter().enumerate() {
        let Some((at, name)) = judge(scan, entry, config) else {
            continue;
        };
        match entry.plugin.and_then(|n| plugins[n].closed) {
            Some((state, reason, related)) => scan.fact(at).set(state, reason, related),
            None => found.push(Skill { at, entry: n, name }),
        }
    }
    limit_sources(scan, &skills.entries, &mut found, config);
    let mut groups: BTreeMap<&str, Vec<&Skill>> = BTreeMap::new();
    for skill in &found {
        groups.entry(&skill.name).or_default().push(skill);
    }
    for group in groups.values_mut() {
        group.sort_by_key(|skill| {
            let entry = &skills.entries[skill.entry];
            (entry.tier, &entry.order)
        });
        compare(scan, group, &skills.entries, &roster.agents);
    }
}

/// Sorts each source by relative directory name before counting successfully loaded skills.
/// Excludes skills beyond the limit from name comparisons.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/skills/loading/skill-root-loader.ts#L244>
fn limit_sources(
    scan: &mut Discovery<'_>,
    entries: &[Entry],
    found: &mut Vec<Skill>,
    config: &Config,
) {
    let setting = config
        .root
        .at(&["skills", "limits", "maxSkillsLoadedPerSource"]);
    let limit = setting.and_then(|n| n.plain()?.as_u64()).unwrap_or(200) as usize;
    let source = setting.map(|n| n.place.file);
    let candidates = config
        .root
        .at(&["skills", "limits", "maxCandidatesPerRoot"])
        .and_then(|n| n.plain()?.as_u64())
        .unwrap_or(300) as usize;
    let mut skipped = std::collections::HashSet::new();
    for group in found.chunk_by_mut(|a, b| entries[a.entry].source == entries[b.entry].source) {
        if group.len() <= limit
            && group.len() <= candidates
            && !setting.is_some_and(|n| n.deferred())
        {
            continue;
        }
        // `localeCompare` depends on the host locale. Non-ASCII directories or too many candidate
        // directories make the selection uncertain.
        // https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/skills/loading/skill-root-discovery.ts#L667
        if group.len() > candidates
            || group.iter().any(|s| !entries[s.entry].order.is_ascii())
            || setting.is_some_and(|n| n.deferred())
        {
            for skill in group {
                scan.fact(skill.at)
                    .set(State::Unconfirmed, Reason::RuntimeRequired, source);
            }
            continue;
        }
        group.sort_by_cached_key(|s| entries[s.entry].order.to_ascii_lowercase());
        skipped.extend(group.iter().skip(limit).map(|s| s.entry));
    }
    found.retain(|skill| {
        if skipped.contains(&skill.entry) {
            scan.fact(skill.at)
                .set(State::Disabled, Reason::OverLimit, source);
            false
        } else {
            true
        }
    });
}

/// Registers a skill and returns its location and name. Returns nothing for skills excluded from
/// comparison.
fn judge(scan: &mut Discovery<'_>, entry: &Entry, config: &Config) -> Option<(Origin, String)> {
    let file = entry.file;
    let shown = scan.catalog.entry_name(file);
    let record = |scan: &mut Discovery<'_>, state, reason, line| {
        let fact = Fact::new(Category::Skills, &shown, state, reason, line);
        scan.record(file, fact);
        None
    };
    if let Some(problem) = scan.catalog.files[file].problem {
        let targets = config.root.at(&["skills", "load", "allowSymlinkTargets"]);
        let allowed = targets.is_some_and(|targets| targets.texts().next().is_some());
        if problem == ReferenceProblem::OutsideScope && !entry.tier.follows_links() && !allowed {
            return record(scan, State::Disabled, Reason::LinkNotLoaded, None);
        }
        scan.incomplete_source(file);
        return None;
    }
    let (size, linked_out) = {
        let reg = scan.catalog.registry[file].as_ref()?;
        // If the entry file is a symbolic link, its target must still be inside the skill
        // directory.
        let folder = reg.path.parent().and_then(crate::fs::paths::real_dir);
        let inside = folder.is_some_and(|folder| reg.stamp.real.starts_with(folder));
        (reg.stamp.size, !inside)
    };
    if linked_out {
        return record(scan, State::Disabled, Reason::LinkNotLoaded, None);
    }
    let limit = config
        .root
        .at(&["skills", "limits", "maxSkillFileBytes"])
        .and_then(|limit| limit.plain()?.as_u64())
        .unwrap_or(FILE_BYTES);
    if size > limit {
        return record(scan, State::Disabled, Reason::TooLarge, None);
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
    let Some(description) = &header.description else {
        // Skills without descriptions don't load.
        return record(scan, State::Invalid, Reason::InvalidDeclaration, Some(1));
    };
    scan.catalog.files[file].description = described(description);
    let (name, line) = match &header.name {
        Some((name, line)) => (name.clone(), Some(*line)),
        None => (shown, None),
    };
    let key = header.text("skillKey").unwrap_or(&name).to_owned();
    let own = config.root.at(&["skills", "entries", &key]);
    let mut fact = Fact::new(
        Category::Skills,
        &name,
        State::Selected,
        Reason::DeclaredHere,
        line,
    );
    let mut fields = Vec::new();
    if header.hidden {
        fields.push("user-invocable");
    }
    if header.manual_only {
        fields.push("disable-model-invocation");
    }
    fact.invocation(
        (!header.hidden).then(|| format!("/skill {}", fact.key)),
        Some(!header.manual_only),
        &fields,
    );
    let switch = own.and_then(|own| own.get("enabled"));
    if let Some(switch) = switch.filter(|switch| switch.switch() == Some(false)) {
        fact.set(
            State::Disabled,
            Reason::SwitchedOff,
            Some(switch.place.file),
        );
    } else {
        // Skills treat only two browser switches as on by default.
        // <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/skills/loading/config.ts#L22-L25>
        limit_by(
            &mut fact,
            header.condition(
                &config.root,
                own,
                &["browser.enabled", "browser.evaluateEnabled"],
            ),
            config,
        );
    }
    Some((scan.record(file, fact)?, name))
}

/// Applies runtime requirements to the result for both skills and hooks.
pub(super) fn limit_by(fact: &mut Fact, condition: Condition, config: &Config) {
    match condition {
        Condition::Met => {}
        Condition::OtherSystem => fact.set(State::Disabled, Reason::OtherSystem, None),
        Condition::SettingOff => fact.set(State::Disabled, Reason::SwitchedOff, config.file),
        Condition::Runtime => fact.set(State::Unconfirmed, Reason::RuntimeRequired, None),
    }
}

/// Compares skills of the same name. `group` runs from lowest to highest priority.
fn compare(scan: &mut Discovery<'_>, group: &[&Skill], entries: &[Entry], agents: &[Agent]) {
    for (n, skill) in group.iter().enumerate() {
        let own = entries[skill.entry].workspace;
        let mut outcomes = Vec::new();
        for agent in agents {
            let sees =
                |workspace: Option<usize>| workspace.is_none() || workspace == agent.workspace;
            if !sees(own) {
                continue;
            }
            let winner = group[n + 1..]
                .iter()
                .rev()
                .find(|other| sees(entries[other.entry].workspace))
                .filter(|other| !scan.same_file(other.at.file, skill.at.file));
            outcomes.push(match (winner, &agent.skills) {
                (Some(winner), _) => Outcome::Replaced(winner.at.file),
                (None, Some((names, place))) if !names.contains(&skill.name) => {
                    Outcome::Unlisted(place.file)
                }
                _ => Outcome::Used,
            });
        }
        settle(scan, skill.at, &outcomes);
    }
}

/// Combines a skill's results across agents.
fn settle(scan: &mut Discovery<'_>, at: Origin, outcomes: &[Outcome]) {
    let used = outcomes.iter().any(|one| matches!(one, Outcome::Used));
    let replaced = outcomes.iter().find_map(|one| match one {
        Outcome::Replaced(file) => Some(*file),
        _ => None,
    });
    let unlisted = outcomes.iter().find_map(|one| match one {
        Outcome::Unlisted(file) => Some(*file),
        _ => None,
    });
    let fact = scan.fact(at);
    match (used, replaced, unlisted) {
        // Some agents use this skill while others use a skill of the same name in their own
        // workspace. Preserve the reason if the skill itself is disabled.
        (true, Some(file), _) if fact.state == State::Selected => {
            fact.set(State::Unconfirmed, Reason::RuntimeRequired, Some(file));
        }
        (false, Some(file), _) => {
            fact.set(State::Overridden, Reason::HigherPriority, Some(file));
        }
        (false, None, Some(file)) if fact.state != State::Disabled => {
            fact.set(State::Disabled, Reason::SwitchedOff, Some(file));
        }
        _ => {}
    }
}

/// Expands `skills.load.extraDirs`.
pub(super) fn extra(scan: &mut Discovery<'_>, skills: &mut Skills, config: &Config, state: &Path) {
    let path = ["skills", "load", "extraDirs"];
    super::folders::each(scan, config, &path, state, |scan, n, dir| {
        scan.layer(Scope::Configured, dir);
        skills.collect(scan, "", Tier::Extra(n), None);
    });
}
