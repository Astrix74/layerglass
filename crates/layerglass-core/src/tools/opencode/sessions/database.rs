//! OpenCode 2.x stores sessions, messages, message blocks, and rules in separate tables. Queries
//! only the copy supplied by the app.
//! <https://github.com/anomalyco/opencode/blob/e78283a2217c8c7501c5b45a4687ab1781f8e8c2/packages/core/src/session/projector.ts>

use crate::sessions::{
    Candidate,
    database::{Database, Revision},
};
use rusqlite::{Connection, Result, params};
use std::path::Path;

/// Message block rows update in place during generation. The message table may also retain embedded
/// blocks.
pub(super) struct Store;

const HEADER: &str =
    "SELECT json_object('type','session','version',version,'time',time_created,'cost',cost,
    'input',tokens_input,'output',tokens_output,'reasoning',tokens_reasoning,
    'read',tokens_cache_read,'write',tokens_cache_write) FROM session_v2 WHERE id=?1";
const MESSAGES:&str="SELECT rowid,id,type,CASE WHEN json_valid(data) THEN json_set(data,'$.type',type) ELSE data END
    FROM session_message WHERE session_id=?1";
const RECENT: &str = "SELECT data FROM session_message WHERE session_id=?1 AND json_valid(data)
    AND coalesce(json_extract(data,'$.model.id'),json_extract(data,'$.metadata.model.id')) IS NOT NULL
    ORDER BY seq DESC LIMIT 1";
const PARTS: &str = "SELECT rowid,data FROM session_part WHERE session_id=?1";
const RULES:&str="SELECT DISTINCT b.rowid,CASE WHEN json_valid(b.value) THEN json_object('type','instructions','files',json(b.value)) ELSE b.value END
    FROM instruction_state AS s JOIN json_each(s.initial_values) AS j
    JOIN instruction_blob AS b ON j.value=b.hash WHERE s.session_id=?1 AND j.key IN ('core/instructions','core/cwd-instructions')";

impl Database for Store {
    /// Parent sessions and forks have separate fields. Forks still appear separately in the list.
    fn list(&self, db: &Connection, path: &Path) -> Result<Vec<Candidate>> {
        db.prepare("SELECT id,directory,parent_id,title,time_updated FROM session_v2")?
            .query_map([], |r| {
                Ok(Candidate {
                    id: r.get(0)?,
                    folder: r.get(1)?,
                    parent: r.get(2)?,
                    title: r.get(3)?,
                    updated: r.get(4)?,
                    path: path.to_owned(),
                    ..Default::default()
                })
            })?
            .collect()
    }

    /// Checks message and block counts and their latest modification times, including replies still
    /// in progress.
    fn revision(&self, db: &Connection, found: &Candidate) -> Result<Revision> {
        db.query_row("SELECT (SELECT count(*) FROM session_message WHERE session_id=?1)
        +(SELECT count(*) FROM session_part WHERE session_id=?1),
        max(time_updated,coalesce((SELECT max(time_updated) FROM session_message WHERE session_id=?1),0),
        coalesce((SELECT max(time_updated) FROM session_part WHERE session_id=?1),0)),title
        FROM session_v2 WHERE id=?1 AND directory IS ?2",
        params![found.id,found.folder],|r| Ok(Revision{count:r.get::<_,i64>(0)? as u64,updated:r.get(1)?,title:r.get(2)?}))
    }

    /// Reads messages and their blocks in order, locating them by row and table number. When blocks
    /// are stored separately, the message's `content` is an empty array.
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
        let mut rules = db.prepare(RULES)?;
        let mut files = rules.query([id])?;
        while let Some(row) = files.next()? {
            if !each(row.get::<_, i64>(0)? * 3 + 2, row.get_ref(1)?.as_str()?) {
                return Ok(());
            }
        }
        let mut messages = db.prepare(&format!("{MESSAGES} ORDER BY seq"))?;
        let mut parts = db.prepare(&format!("{PARTS} AND message_id=?2 ORDER BY ordinal"))?;
        let mut rows = messages.query([id])?;
        while let Some(row) = rows.next()? {
            if !each(row.get::<_, i64>(0)? * 3, row.get_ref(3)?.as_str()?) {
                break;
            }
            if row.get_ref(2)?.as_str()? == "assistant" {
                let mut blocks = parts.query(params![id, row.get_ref(1)?])?;
                while let Some(part) = blocks.next()? {
                    if !each(part.get::<_, i64>(0)? * 3 + 1, part.get_ref(1)?.as_str()?) {
                        return Ok(());
                    }
                }
            }
        }
        Ok(())
    }

    /// Reads the latest message with a model ID. Messages don't record a Git branch.
    fn recent(&self, db: &Connection, id: &str, each: &mut dyn FnMut(&str) -> bool) -> Result<()> {
        let mut messages = db.prepare(RECENT)?;
        let mut rows = messages.query([id])?;
        while let Some(row) = rows.next()? {
            if !each(row.get_ref(0)?.as_str()?) {
                break;
            }
        }
        Ok(())
    }

    /// Includes the session ID when expanding content to avoid reading another session.
    fn one(&self, db: &Connection, id: &str, key: i64) -> Result<String> {
        let (query, column) = match key.rem_euclid(3) {
            0 => (format!("{MESSAGES} AND rowid=?2"), 3),
            1 => (format!("{PARTS} AND rowid=?2"), 1),
            _ => (format!("{RULES} AND b.rowid=?2"), 1),
        };
        db.prepare(&query)?
            .query_row(params![id, key.div_euclid(3)], |row| row.get(column))
    }
}
