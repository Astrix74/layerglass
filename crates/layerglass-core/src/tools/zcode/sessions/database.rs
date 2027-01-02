//! ZCode assigns sequence numbers to messages and content blocks, though older messages may lack
//! them. Fetches IDs first and bodies separately to avoid sorting long outputs.
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/messages.ts>

use crate::sessions::{
    Candidate,
    database::{Database, Revision},
};
use rusqlite::{Connection, Result, params};
use std::path::Path;

/// Messages occupy even positions and content blocks occupy odd positions. Both are scoped to the
/// current session.
pub(super) struct Store;

const VERSION:&str="SELECT
    (SELECT count(*) FROM message WHERE session_id=?1) + (SELECT count(*) FROM part WHERE session_id=?1),
    max(time_updated, coalesce((SELECT max(time_updated) FROM message WHERE session_id=?1),0),
        coalesce((SELECT max(time_updated) FROM part WHERE session_id=?1),0)),title
    FROM session WHERE id=?1 AND directory IS ?2 AND time_deleted IS NULL";
const HEADER: &str = "SELECT json_object('type','session','version',version,'created',time_created)
    FROM session WHERE id=?1 AND time_deleted IS NULL";
const MESSAGES: &str = "SELECT 2*rowid,id FROM message WHERE session_id=?1
    ORDER BY sequence IS NULL,sequence,time_created,rowid";
const RECENT: &str = "SELECT data FROM message WHERE session_id=?1 AND json_valid(data)
    AND coalesce(json_extract(data,?2),json_extract(data,?3)) IS NOT NULL
    ORDER BY sequence IS NULL DESC,sequence DESC,time_created DESC,rowid DESC LIMIT 1";
const PARTS: &str = "SELECT 2*rowid+1 FROM part WHERE session_id=?1 AND message_id=?2
    ORDER BY sequence IS NULL,sequence,time_created,id";
const MESSAGE: &str = "SELECT data FROM message WHERE session_id=?1 AND rowid=?2";
const PART: &str = "SELECT data FROM part WHERE session_id=?1 AND rowid=?2";

// Newer versions maintain usage tables separately. Messages remain readable in older databases
// without these tables.
// <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/storage/session-store/schema.baseline.sql>
const REQUESTS:&str="SELECT assistant_message_id,json_object('type','request','modelId',model_id,'provider',provider_id,
    'tokens',json_object('input',input_tokens,'output',output_tokens,'reasoning',reasoning_tokens,'cache',json_object('read',cache_read_input_tokens,'write',cache_creation_input_tokens)))
    FROM model_usage WHERE session_id=?1 AND assistant_message_id IS NOT NULL AND status='completed' ORDER BY started_at,rowid";
const WORK:&str="SELECT user_message_id,json_object('type','duration','durationMs',duration_ms)
    FROM turn_usage WHERE session_id=?1 AND user_message_id IS NOT NULL AND duration_ms IS NOT NULL";
const MEASURED:&str="SELECT CASE WHEN u.tool_call_id IS NULL THEN p.data ELSE json_set(p.data,'$.measurement',
    json_object('exitCode',u.exit_code,'durationMs',u.duration_ms,'truncated',u.truncated,'bytes',u.output_bytes)) END
    FROM part p LEFT JOIN tool_usage u ON u.session_id=p.session_id AND u.tool_call_id=CASE WHEN json_valid(p.data) THEN json_extract(p.data,'$.callID') END
    WHERE p.session_id=?1 AND p.rowid=?2";

/// Groups usage by message. Reads only numbers and model names, leaving request contents untouched.
fn measurements(
    db: &Connection,
    id: &str,
    query: &str,
) -> Result<std::collections::HashMap<String, Vec<String>>> {
    let mut result = std::collections::HashMap::<String, Vec<String>>::new();
    if let Ok(mut q) = db.prepare(query) {
        let mut rows = q.query([id])?;
        while let Some(r) = rows.next()? {
            result.entry(r.get(0)?).or_default().push(r.get(1)?);
        }
    }
    Ok(result)
}

/// Joins tool usage by call ID. Returns the original content blocks for older versions without the
/// table.
fn part_query(db: &Connection) -> Result<rusqlite::Statement<'_>> {
    db.prepare(MEASURED).or_else(|_| db.prepare(PART))
}

impl Database for Store {
    /// A branch's `parent_id` points to the source session, but the branch is an independent user
    /// session.
    fn list(&self, db: &Connection, path: &Path) -> Result<Vec<Candidate>> {
        let sql = format!(
            "SELECT id, directory, CASE WHEN task_type IN {} THEN parent_id END,
             title,time_updated FROM session WHERE time_deleted IS NULL",
            super::CHILD_TYPES
        );
        db.prepare(&sql)?
            .query_map([], |row| {
                Ok(Candidate {
                    id: row.get(0)?,
                    folder: row.get(1)?,
                    parent: row.get(2)?,
                    title: row.get(3)?,
                    updated: row.get(4)?,
                    path: path.to_owned(),
                    ..Default::default()
                })
            })?
            .collect()
    }

    /// The last block can change in place when a tool finishes.
    fn revision(&self, db: &Connection, found: &Candidate) -> Result<Revision> {
        let mut revision = db.query_row(VERSION, params![found.id, found.folder], |row| {
            Ok(Revision {
                count: row.get::<_, i64>(0)? as u64,
                updated: row.get(1)?,
                title: row.get(2)?,
            })
        })?;
        // Timing information or a command's exit code may arrive after the assistant message ends.
        for table in ["tool_usage", "turn_usage", "model_usage"] {
            let sql = format!(
                "SELECT count(*),coalesce(max(completed_at),0) FROM {table} WHERE session_id=?1"
            );
            if let Ok(mut q) = db.prepare(&sql) {
                let (count, latest) =
                    q.query_row([&found.id], |r| Ok((r.get::<_, i64>(0)? as u64, r.get(1)?)))?;
                revision.count = revision.count.saturating_add(count);
                revision.updated = revision.updated.max(latest);
            }
        }
        Ok(revision)
    }

    /// Passes the message to the decoder to identify the speaker, then passes each of its blocks.
    fn visit(
        &self,
        db: &Connection,
        id: &str,
        each: &mut dyn FnMut(i64, &str) -> bool,
    ) -> Result<()> {
        let header: String = db.query_row(HEADER, [id], |row| row.get(0))?;
        if !each(0, &header) {
            return Ok(());
        }
        let mut messages = db.prepare(MESSAGES)?;
        let mut parts = db.prepare(PARTS)?;
        let mut message = db.prepare(MESSAGE)?;
        let mut part = part_query(db)?;
        let mut requests = measurements(db, id, REQUESTS)?;
        let mut durations = measurements(db, id, WORK)?;
        let mut rows = messages.query([id])?;
        while let Some(row) = rows.next()? {
            let key: i64 = row.get(0)?;
            if !message.query_row(params![id, key / 2], |r| {
                Ok(each(key, r.get_ref(0)?.as_str()?))
            })? {
                break;
            }
            let message_id = row.get_ref(1)?.as_str()?;
            for request in requests.remove(message_id).into_iter().flatten() {
                if !each(key, &request) {
                    return Ok(());
                }
            }
            let mut blocks = parts.query(params![id, row.get_ref(1)?])?;
            while let Some(block) = blocks.next()? {
                let key: i64 = block.get(0)?;
                if !part.query_row(params![id, key.div_euclid(2)], |r| {
                    Ok(each(key, r.get_ref(0)?.as_str()?))
                })? {
                    return Ok(());
                }
            }
            for duration in durations.remove(message_id).into_iter().flatten() {
                if !each(key, &duration) {
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    /// Every message records the model, but only some user messages record the branch. Looks up the
    /// latest mention of each separately.
    fn recent(&self, db: &Connection, id: &str, each: &mut dyn FnMut(&str) -> bool) -> Result<()> {
        let branch = "$.contextSnapshot.envInfo.gitBranch";
        let mut messages = db.prepare(RECENT)?;
        for (first, second) in [("$.modelId", "$.modelSelection.modelId"), (branch, branch)] {
            let mut rows = messages.query([id, first, second])?;
            if let Some(row) = rows.next()?
                && !each(row.get_ref(0)?.as_str()?)
            {
                break;
            }
        }
        Ok(())
    }

    /// Expansion and search use row IDs from the original tables.
    fn one(&self, db: &Connection, id: &str, key: i64) -> Result<String> {
        let mut query = if key % 2 == 0 {
            db.prepare(MESSAGE)?
        } else {
            part_query(db)?
        };
        query.query_row(params![id, key.div_euclid(2)], |row| row.get(0))
    }
}
