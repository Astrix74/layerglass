//! Combines ZCode's local projects, tasks, and command-line working directories. Desktop deletion
//! and archive records take precedence over older settings and sessions.
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/services/src/project-storage/schema.ts>
use crate::{
    reading::Builder,
    tools::{ProjectDatabases, Records, project_file, used_project},
};
use rusqlite::Connection;
use serde::Deserialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

const SETTINGS: &str = "v2/setting.json";
const INDEX: &str = "v2/tasks-index.sqlite";
pub(super) const SESSIONS: &str = "cli/db/db.sqlite";

/// Two independent sets of desktop project records.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Settings {
    recent_projects: Vec<PathBuf>,
    last_workspace_session: Vec<Workspace>,
}

/// Remote workspaces can also store local paths, so both type and purpose matter.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Workspace {
    kind: String,
    workspace_path: PathBuf,
    workspace_purpose: Option<String>,
}

/// The desktop client manages root directories by project and tracks archive and deletion status
/// separately for each task.
#[derive(Default)]
struct Desktop {
    roots: Records,
    removed: HashSet<PathBuf>,
    hidden_tasks: HashSet<String>,
}

/// Keeps only local directories. If several projects share a directory, keeps it as long as any
/// project still uses it.
fn desktop(db: &Connection) -> rusqlite::Result<Desktop> {
    let mut desktop = Desktop::default();
    let mut projects = db.prepare(
        "SELECT r.root_path, p.deleted, p.updated_at FROM projects p
         JOIN project_roots r USING(project_id) WHERE p.host_id='local'",
    )?;
    let mut rows = projects.query([])?;
    while let Some(row) = rows.next()? {
        let path = PathBuf::from(row.get::<_, String>(0)?);
        if row.get::<_, bool>(1)? {
            desktop.removed.insert(path);
        } else {
            used_project(&mut desktop.roots, path, row.get(2)?);
        }
    }
    desktop
        .removed
        .retain(|path| !desktop.roots.contains_key(path));

    // For a managed worktree, `workspace_path` identifies the owning project and `root_path` is the
    // working directory.
    // <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/services/src/project-storage/project-repository.ts#L129-L134>
    let mut tasks = db.prepare(
        "SELECT t.workspace_path, t.updated_at, t.task_id,
            t.archived OR t.deleted OR coalesce(t.cli_deleted,0)
            OR (t.project_id IS NOT NULL AND coalesce(p.deleted,1))
         FROM tasks t LEFT JOIN projects p ON p.project_id=t.project_id AND p.host_id=t.host_id
         WHERE t.host_id='local'",
    )?;
    let mut rows = tasks.query([])?;
    while let Some(row) = rows.next()? {
        if row.get::<_, bool>(3)? {
            desktop.hidden_tasks.insert(row.get(2)?);
        } else {
            used_project(
                &mut desktop.roots,
                PathBuf::from(row.get::<_, String>(0)?),
                row.get(1)?,
            );
        }
    }
    Ok(desktop)
}

/// Counts an independent session branch as a project opening. Uses the working directory for older
/// sessions without a recorded project.
/// <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/sessions.ts#L143-L152>
fn sessions(db: &Connection, hidden: &HashSet<String>) -> rusqlite::Result<Records> {
    let directory = if db.column_exists(None, "session", "owner_project_path")? {
        "coalesce(nullif(owner_project_path,''),directory)"
    } else {
        "directory"
    };
    let mut sql = format!(
        "SELECT {directory}, time_updated, id FROM session
         WHERE time_archived IS NULL AND time_deleted IS NULL
         AND task_type NOT IN {}",
        super::sessions::CHILD_TYPES
    );
    if db.column_exists(None, "session", "workspace_id")? {
        sql.push_str(" AND coalesce(workspace_id,'') NOT LIKE 'remote:%'");
    }
    if db.table_exists(None, "session_purge")? {
        sql.push_str(" AND NOT EXISTS (SELECT 1 FROM session_purge WHERE session_id=session.id)");
    }
    let mut query = db.prepare(&sql)?;
    let mut rows = query.query([])?;
    let mut records = Records::new();
    while let Some(row) = rows.next()? {
        if !hidden.contains(row.get_ref(2)?.as_str()?) {
            used_project(
                &mut records,
                PathBuf::from(row.get::<_, String>(0)?),
                row.get(1)?,
            );
        }
    }
    Ok(records)
}

/// Adds recent projects from older settings. Excludes system-generated conversations and
/// directories for uncategorized tasks from user projects.
/// <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/services/src/project-storage/migrate-projects.ts#L103-L154>
pub(super) fn records(b: &mut Builder, home: &Path, databases: &mut ProjectDatabases) -> Records {
    b.watch_entry(&home.join(SETTINGS));
    let settings: Settings = project_file(home, SETTINGS).unwrap_or_default();
    let Desktop {
        mut roots,
        mut removed,
        hidden_tasks,
    } = databases.read(home, INDEX, desktop).unwrap_or_default();
    if let Some(history) = databases.read(home, SESSIONS, |db| sessions(db, &hidden_tasks)) {
        for (path, record) in history {
            let entry = roots.entry(path).or_default();
            entry.used = true;
            entry.last_used = entry.last_used.max(record.last_used);
        }
    }
    for path in settings.recent_projects {
        used_project(&mut roots, path, 0);
    }
    for workspace in settings.last_workspace_session {
        if workspace.kind != "local" {
            continue;
        }
        match workspace.workspace_purpose.as_deref() {
            None | Some("project") => used_project(&mut roots, workspace.workspace_path, 0),
            Some("conversation") => {
                removed.insert(workspace.workspace_path);
            }
            _ => {}
        }
    }
    let system = home.join("workspace");
    roots.retain(|path, _| !path.starts_with(&system) && !removed.contains(path));
    roots
}
