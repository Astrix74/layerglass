//! Reads session windows and the current branch from a copy of each agent's SQLite database.
//! Locates content by window ID and event sequence number.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/state/openclaw-agent-schema.sql>

use crate::sessions::{
    Candidate,
    database::{Database, Revision},
};
use rusqlite::{Connection, Result, Row, params, types::ValueRef};
use ruzstd::decoding::StreamingDecoder;
use std::{borrow::Cow, io::Read, path::Path};

/// Reads only the current branch. Retracted or rewritten events stay out of reviews.
pub(super) struct Store;

const MAX_EVENT: usize = 4 * 1024 * 1024;
const LIST: &str = "SELECT w.session_id,w.session_key,coalesce(nullif(n.label,''),nullif(w.display_name,''),nullif(n.display_name,'')),
    coalesce(w.transcript_updated_at,w.updated_at),
    CASE WHEN w.reason IS NOT 'fork' THEN coalesce(
        CASE WHEN json_valid(n.entry_json) THEN json_extract(n.entry_json,'$.spawnedBySessionId') END,
        parent.current_session_id) END, coalesce(w.channel,n.created_via)
    FROM session_windows w JOIN session_nodes n ON w.session_key=n.session_key
    LEFT JOIN session_nodes parent ON parent.session_key=coalesce(w.spawned_by,n.spawned_by)
    WHERE coalesce(n.created_via,'') NOT IN ('cron','internal')
    AND EXISTS (SELECT 1 FROM session_transcript_active_events a WHERE a.session_id=w.session_id)";
const REVISION: &str = "SELECT (SELECT count(*) FROM transcript_events WHERE session_id=?1),
    max(w.updated_at,coalesce(w.transcript_updated_at,0),coalesce(i.updated_at,0),n.updated_at),
    coalesce(nullif(n.label,''),nullif(w.display_name,''),nullif(n.display_name,''))
    FROM session_windows w JOIN session_nodes n ON n.session_key=w.session_key
    LEFT JOIN session_transcript_index_state i ON w.session_id=i.session_id WHERE w.session_id=?1
    AND EXISTS (SELECT 1 FROM session_transcript_active_events a WHERE a.session_id=w.session_id)";
const SETTINGS: &str =
    "SELECT json_object('type','settings','effort',json_extract(n.entry_json,'$.thinkingLevel'),
    'permission',json_extract(n.entry_json,'$.elevatedLevel')) FROM session_nodes n
    WHERE n.current_session_id=?1 AND json_valid(n.entry_json)";
const HEADER: &str = "SELECT e.seq,e.event_json,e.event_zstd,e.event_utf8_bytes
    FROM transcript_events e WHERE e.session_id=?1
    AND e.seq=(SELECT min(seq) FROM transcript_events WHERE session_id=?1)
    AND NOT EXISTS (SELECT 1 FROM session_transcript_active_events a WHERE a.session_id=?1 AND a.event_seq=e.seq)";
const EVENTS: &str = "SELECT e.seq,e.event_json,e.event_zstd,e.event_utf8_bytes
    FROM session_transcript_active_events a JOIN transcript_events e ON e.session_id=a.session_id AND e.seq=a.event_seq
    WHERE a.session_id=?1 ORDER BY a.active_position";
const RECENT: &str = "SELECT e.seq,e.event_json,e.event_zstd,e.event_utf8_bytes
    FROM session_transcript_active_events a JOIN transcript_events e ON e.session_id=a.session_id AND e.seq=a.event_seq
    WHERE a.session_id=?1 ORDER BY a.active_position DESC LIMIT 20";
const ONE: &str = "SELECT seq,event_json,event_zstd,event_utf8_bytes FROM transcript_events WHERE session_id=?1 AND seq=?2";

impl Database for Store {
    /// Groups child sessions by parent session ID and uses each child's session key to match it to
    /// the tool call that started it.
    fn list(&self, db: &Connection, path: &Path) -> Result<Vec<Candidate>> {
        db.prepare(LIST)?
            .query_map([], |row| {
                Ok(Candidate {
                    id: row.get(0)?,
                    reference: row.get(1)?,
                    title: row.get(2)?,
                    updated: row.get(3)?,
                    parent: row.get(4)?,
                    client: row.get(5)?,
                    path: path.to_owned(),
                    ..Default::default()
                })
            })?
            .collect()
    }

    /// New messages, branch switches, and changes to session settings all affect the details.
    fn revision(&self, db: &Connection, found: &Candidate) -> Result<Revision> {
        db.query_row(REVISION, [&found.id], |r| {
            Ok(Revision {
                count: r.get::<_, i64>(0)? as u64,
                updated: r.get(1)?,
                title: r.get(2)?,
            })
        })
    }

    /// Passes rows that fail to decompress to the decoder for counting. Later events still appear
    /// as usual.
    fn visit(
        &self,
        db: &Connection,
        id: &str,
        each: &mut dyn FnMut(i64, &str) -> bool,
    ) -> Result<()> {
        let mut settings = db.prepare(SETTINGS)?;
        let mut state = settings.query([id])?;
        if let Some(row) = state.next()?
            && !each(-1, row.get_ref(0)?.as_str()?)
        {
            return Ok(());
        }
        // The session header may be stored separately. If the active event projection is missing,
        // don't treat retracted messages as part of the current branch.
        let mut header = db.prepare(HEADER)?;
        let mut first = header.query([id])?;
        if let Some(row) = first.next()?
            && let Some(line) = event(row)?
            && serde_json::from_str::<serde_json::Value>(&line)
                .is_ok_and(|v| v["type"] == "session")
            && !each(row.get(0)?, &line)
        {
            return Ok(());
        }
        let mut events = db.prepare(EVENTS)?;
        let mut rows = events.query([id])?;
        while let Some(row) = rows.next()? {
            let line = event(row)?;
            if !each(row.get(0)?, line.as_deref().unwrap_or_default()) {
                break;
            }
        }
        Ok(())
    }

    /// Checks up to 20 recent events on the active transcript branch for the model, decompressing
    /// events as needed. Replies don't record a Git branch.
    fn recent(&self, db: &Connection, id: &str, each: &mut dyn FnMut(&str) -> bool) -> Result<()> {
        let mut events = db.prepare(RECENT)?;
        let mut rows = events.query([id])?;
        while let Some(row) = rows.next()? {
            if !each(event(row)?.as_deref().unwrap_or_default()) {
                break;
            }
        }
        Ok(())
    }

    /// Uses the same size limit, sequence number, and database copy when expanding an event.
    fn one(&self, db: &Connection, id: &str, key: i64) -> Result<String> {
        db.query_row(ONE, params![id, key], |row| {
            event(row)?
                .map(Cow::into_owned)
                .ok_or(rusqlite::Error::InvalidQuery)
        })
    }
}

/// Borrows text directly from SQLite for plain events. Keeps at most one decompressed event at a
/// time.
fn event<'a>(row: &'a Row<'_>) -> Result<Option<Cow<'a, str>>> {
    match (row.get_ref(1)?, row.get_ref(2)?, row.get_ref(3)?) {
        (ValueRef::Text(bytes), ValueRef::Null, _) if bytes.len() <= MAX_EVENT => {
            Ok(std::str::from_utf8(bytes).ok().map(Cow::Borrowed))
        }
        (ValueRef::Null, ValueRef::Blob(bytes), ValueRef::Integer(size)) => {
            Ok(decompress(bytes, size).map(Cow::Owned))
        }
        _ => Ok(None),
    }
}

/// Limits the window, input, and output sizes. Reads one extra byte to detect content longer than
/// the declared length.
fn decompress(bytes: &[u8], size: i64) -> Option<String> {
    let size = usize::try_from(size).ok()?;
    if !(1..=MAX_EVENT).contains(&size) || bytes.len() > MAX_EVENT {
        return None;
    }
    let mut decoder = StreamingDecoder::new_with_max_window_size(bytes, MAX_EVENT as u64).ok()?;
    let mut text = String::with_capacity(size);
    decoder
        .by_ref()
        .take(size as u64 + 1)
        .read_to_string(&mut text)
        .ok()?;
    (text.len() == size && decoder.into_inner().is_empty()).then_some(text)
}
