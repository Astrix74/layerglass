//! Gets the directories actually used from OpenCode project records and main sessions.
//! <https://github.com/anomalyco/opencode/blob/e78283a2217c8c7501c5b45a4687ab1781f8e8c2/packages/core/src/project/sql.ts#L12-L32>

use crate::tools::{Records, used_project};
use rusqlite::Connection;
use std::path::PathBuf;

/// The local database for the default personal configuration.
pub(super) const DATABASE: &str = ".local/share/opencode/opencode.db";

/// The legacy `global` value isn't a directory. Groups sessions by their actual working directory
/// to preserve separate worktrees and sessions started in subdirectories.
pub(super) fn records(db: &Connection) -> rusqlite::Result<Records> {
    let mut query = db.prepare(
        "WITH visible AS (
            SELECT id, worktree, coalesce(nullif(time_active,0),time_updated) AS active
            FROM project WHERE time_archived IS NULL AND id NOT LIKE 'scratch-%'
         )
         SELECT worktree, active FROM visible WHERE id <> 'global'
         UNION ALL
         SELECT s.directory, max(s.time_updated) FROM session_v2 AS s
         JOIN visible AS p ON p.id=s.project_id
         WHERE s.parent_id IS NULL AND s.time_archived IS NULL GROUP BY s.directory",
    )?;
    let mut rows = query.query([])?;
    let mut records = Records::new();
    while let Some(row) = rows.next()? {
        used_project(
            &mut records,
            PathBuf::from(row.get::<_, String>(0)?),
            row.get(1)?,
        );
    }
    Ok(records)
}
