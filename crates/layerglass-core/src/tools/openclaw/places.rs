//! OpenClaw configuration paths. The state directory defaults to `~/.openclaw`. Environment
//! variables can relocate it or set the main configuration path separately. Personal skills, hooks
//! and plugins follow the main file's directory unless the state directory is explicitly set. The
//! configuration determines the workspaces.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/paths.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/infra/config-dir.ts>
use crate::sources::Discovery;
use std::path::{Path, PathBuf};

pub(super) const STATE: &str = "OPENCLAW_STATE_DIR";
pub(super) const CONFIG: &str = "OPENCLAW_CONFIG_PATH";
/// Environment variable that relocates the default workspace.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/workspace-default-path.ts>
const WORKSPACE: &str = "OPENCLAW_WORKSPACE_DIR";
pub(super) const ROOT: &str = ".openclaw";

/// Paths used by one setup.
pub(super) struct Places {
    /// The state directory containing agent data and the default workspace.
    pub state: PathBuf,
    pub config: PathBuf,
    /// The directory containing personal skills, hooks, and plugins.
    pub shared: PathBuf,
    /// The workspace to use when none is specified.
    pub workspace: PathBuf,
    /// Whether this is the default state directory. Only then does Layerglass read
    /// `~/.agents/skills`.
    pub default: bool,
}

impl Places {
    /// Applies environment variables only to the setup they point to. Uses the default relative
    /// paths for other registered directories.
    pub(super) fn find(scan: &mut Discovery<'_>) -> Self {
        let moved = scan.named_path(STATE);
        let default = scan.roots.home.join(ROOT);
        let named = moved.clone().unwrap_or_else(|| default.clone());
        let state = scan.home.map_or_else(|| named.clone(), Path::to_path_buf);
        let config = scan.named_path(CONFIG).filter(|_| state == named);
        let shared = match &config {
            Some(config) if moved.is_none() => config.parent().map(Path::to_path_buf),
            _ => None,
        };
        let workspace = scan.named_path(WORKSPACE).filter(|_| state == named);
        Self {
            workspace: workspace.unwrap_or_else(|| state.join("workspace")),
            shared: shared.unwrap_or_else(|| state.clone()),
            config: config.unwrap_or_else(|| state.join("openclaw.json")),
            default: state == default,
            state,
        }
    }
}
