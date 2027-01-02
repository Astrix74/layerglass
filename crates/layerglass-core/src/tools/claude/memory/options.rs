//! Effective settings for reading instructions. Compiles exclusion patterns once per read of this
//! kind and checks both the path as written and its safely resolved target. See instructionFiles,
//! claudeMdExcludes, and autoMemoryDirectory in <https://code.claude.com/docs/en/memory>.

use crate::fs::paths::{self, Roots};
use crate::model::{MemoryOff, Source};
use crate::tools::claude::settings::Effective;
use globset::{GlobBuilder, GlobMatcher};
use std::path::{Path, PathBuf};

/// Which instructions to select at startup. The default falls back to AGENTS.md when the project
/// has no Claude instructions.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    /// Selects Claude instructions if present, otherwise AGENTS.md.
    Either,
    /// Reads both kinds, with Claude instructions first in each directory.
    Both,
    Claude,
    /// Early versions read AGENTS.md only through explicit imports.
    Legacy,
    Managed,
}

/// The mode and exclusion matchers shared by one read of the tool or project page.
pub(in crate::tools::claude) struct Options {
    /// The registered version. Without it, current rules provide only an estimate and can't
    /// establish what the current session supports.
    pub(super) version: Option<String>,
    /// The effective value of instructionFiles.
    pub(super) mode: Mode,
    /// Every valid glob participates in matching. Invalid patterns stay in the original settings
    /// row.
    excludes: Vec<GlobMatcher>,
    /// The project's real working directory and external import approval record. Empty for personal
    /// and managed configuration.
    pub(super) workspace: Option<(PathBuf, Option<bool>)>,
}

impl Options {
    /// Reads options from the single set of effective settings. Reverts to reading Claude
    /// instructions when the built-in plugin is disabled.
    pub fn read(effective: &Effective, version: Option<&str>) -> Self {
        // The AGENTS.md section of the official memory documentation lists the versions that
        // introduced direct loading and renamed the plugin.
        const DIRECT: [u32; 3] = [2, 1, 277];
        const RENAMED: [u32; 3] = [2, 1, 285];
        let installed = version.and_then(|v| {
            let mut parts = v.trim_start_matches('v').split('.');
            Some([
                parts.next()?.parse::<u32>().ok()?,
                parts.next()?.parse().ok()?,
                parts.next()?.parse().ok()?,
            ])
        });
        let ids: &[&str] = match installed {
            Some(v) if v < DIRECT => &[],
            Some(v) if v < RENAMED => &["agents-md@builtin"],
            _ => &["cc-plugin-agents-md@builtin", "agents-md@builtin"],
        };
        let disabled = ids.iter().find_map(|id| {
            effective
                .get(&["enabledPlugins", id])
                .and_then(|value| value.boolean())
        }) == Some(false);
        let chosen = ids.iter().find_map(|id| {
            effective
                .get(&["pluginConfigs", id, "options", "instructionFiles"])
                .and_then(|value| value.text())
        });
        let mode = if ids.is_empty() {
            Mode::Legacy
        } else if disabled {
            Mode::Claude
        } else {
            match chosen {
                Some("claude-md-and-agents-md") => Mode::Both,
                Some("claude-md") => Mode::Claude,
                Some("managed-only") => Mode::Managed,
                _ => Mode::Either,
            }
        };
        let excludes = effective
            .strings("claudeMdExcludes")
            .into_iter()
            .filter_map(|pattern| {
                GlobBuilder::new(pattern)
                    .literal_separator(true)
                    .backslash_escape(true)
                    .empty_alternates(true)
                    .build()
                    .ok()
                    .map(|glob| glob.compile_matcher())
            })
            .collect();
        Self {
            version: version.map(str::to_owned),
            mode,
            excludes,
            workspace: None,
        }
    }

    /// A change to the project's exclusion patterns or instruction mode requires reevaluating every
    /// import path.
    pub(super) fn same_selection(&self, other: &Self) -> bool {
        self.mode == other.mode
            && self
                .excludes
                .iter()
                .map(|m| m.glob().glob())
                .eq(other.excludes.iter().map(|m| m.glob().glob()))
    }

    /// Managed instructions and auto memory keep only inherited restrictions. Other files also
    /// follow the startup mode and path exclusions.
    pub fn off(
        &self,
        path: &Path,
        source: Source,
        inherited: Option<MemoryOff>,
        at_launch: bool,
    ) -> Option<MemoryOff> {
        if source == Source::Managed || source == Source::AutoMemory {
            return inherited;
        }
        inherited.or_else(|| {
            if at_launch && self.mode == Mode::Managed {
                Some(MemoryOff::InstructionMode)
            } else if self.excluded(path) {
                Some(MemoryOff::Excluded)
            } else {
                None
            }
        })
    }

    /// Checks only imports from project instructions and linked rules. Ordinary ancestor files,
    /// personal imports, and Markdown links are exempt.
    pub(super) fn outside(&self, real: &Path, source: Source) -> bool {
        matches!(source, Source::Project | Source::Local)
            && self
                .workspace
                .as_ref()
                .is_some_and(|(root, _)| !real.starts_with(root))
    }

    /// Keeps the entry and its source without including it in the expected load order if no
    /// explicit approval is found.
    pub(super) fn approval(&self, real: &Path, source: Source) -> Option<MemoryOff> {
        if !self.outside(real, source) {
            return None;
        }
        match self.workspace.as_ref()?.1 {
            Some(true) => None,
            Some(false) => Some(MemoryOff::ExternalApprovalFalse),
            None => Some(MemoryOff::ExternalApproval),
        }
    }

    /// Matches globs only against path strings in memory. Resolves symbolic links within the core's
    /// existing local disk boundaries.
    fn excluded(&self, path: &Path) -> bool {
        let real = paths::follow(path);
        self.excludes.iter().any(|pattern| {
            pattern.is_match(path) || real.as_ref().is_some_and(|path| pattern.is_match(path))
        })
    }
}

/// The auto memory directory and whether it applies. Relative paths are invalid, so the project
/// uses its default directory instead.
pub(super) fn auto_directory(
    roots: &Roots,
    default: PathBuf,
    effective: &Effective,
) -> (PathBuf, Option<MemoryOff>) {
    let choice = effective.get(&["autoMemoryDirectory"]).filter(|value| {
        value
            .text()
            .is_some_and(|text| Path::new(text).is_absolute() || text.starts_with("~/"))
    });
    let directory = choice
        .and_then(|value| value.text())
        .map_or(default, |text| roots.resolve(text, &roots.home));
    let disabled_by_env = effective
        .get(&["env", "CLAUDE_CODE_DISABLE_AUTO_MEMORY"])
        .and_then(|value| value.text())
        == Some("1");
    let off = if disabled_by_env || effective.boolean("autoMemoryEnabled") == Some(false) {
        Some(MemoryOff::Disabled)
    } else if choice
        .is_some_and(|value| matches!(value.document.source, Source::Project | Source::Local))
        && effective
            .get(&["permissions", "blockReadsOutsideWorkingDirectories"])
            .and_then(|value| value.boolean())
            == Some(true)
    {
        Some(MemoryOff::RestrictedDirectory)
    } else {
        None
    };
    (directory, off)
}
