use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::str::FromStr;
use std::time::UNIX_EPOCH;

use agent_protocol::{Commitment, CommitmentAction, CommitmentStatus, MemoryEdgeKind, ProjectId};
use chrono::{DateTime, Duration, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use tracing::warn;

use crate::memory::commitments::{commitment_matches_filter, extract_commitments};
use crate::memory::error::MemoryError;
use crate::memory::markdown::{ParsedMemoryFile, read_markdown_file, truncate_utf8};

pub const INDEX_FILE_NAME: &str = "index.sqlite";
pub const DEFAULT_MAX_SNIPPET_BYTES: usize = 512;
pub const MAX_MEMORY_FILES: usize = 5000;
const SCHEMA_VERSION: &str = "2";

#[derive(Debug, Clone, PartialEq)]
pub struct IndexSearchHit {
    pub id: String,
    pub score: f64,
    pub snippet: String,
}

#[derive(Debug, Clone)]
struct MetaRow {
    id: String,
    mtime_nanos: i64,
    file_size: i64,
}

pub fn open_or_init(scope_dir: &Path) -> Result<Connection, MemoryError> {
    fs::create_dir_all(scope_dir)?;
    let db_path = scope_dir.join(INDEX_FILE_NAME);

    match try_open_and_migrate(&db_path) {
        Ok(conn) => Ok(conn),
        Err(err) if !index_needs_rebuild(&err) => Err(err),
        Err(err) => {
            warn!(
                path = %db_path.display(),
                error = %err,
                "rebuilding corrupted or incompatible memory FTS5 index"
            );
            remove_sqlite_files(&db_path);
            try_open_and_migrate(&db_path)
        }
    }
}

pub fn rebuild(scope_dir: &Path) -> Result<usize, MemoryError> {
    fs::create_dir_all(scope_dir)?;
    let db_path = scope_dir.join(INDEX_FILE_NAME);
    remove_sqlite_files(&db_path);
    let (_conn, count) = sync_from_disk(scope_dir)?;
    Ok(count)
}

pub fn sync_from_disk(scope_dir: &Path) -> Result<(Connection, usize), MemoryError> {
    let mut conn = open_or_init(scope_dir)?;

    let mut existing: HashMap<String, MetaRow> = HashMap::new();
    {
        let mut stmt =
            conn.prepare("SELECT file_name, id, mtime_nanos, file_size FROM memories_meta")?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                MetaRow {
                    id: row.get(1)?,
                    mtime_nanos: row.get(2)?,
                    file_size: row.get(3)?,
                },
            ))
        })?;
        for row in rows {
            let (file_name, meta) = row?;
            existing.insert(file_name, meta);
        }
    }

    let mut seen_files: HashSet<String> = HashSet::new();
    let mut to_upsert: Vec<(String, ParsedMemoryFile, i64, i64)> = Vec::new();

    if scope_dir.exists() {
        let mut scanned = 0usize;
        for dir_entry in fs::read_dir(scope_dir)? {
            if scanned >= MAX_MEMORY_FILES {
                warn!(
                    path = %scope_dir.display(),
                    max_files = MAX_MEMORY_FILES,
                    "memory directory scan cap reached during FTS5 sync; skipping remaining files"
                );
                break;
            }
            let dir_entry = dir_entry?;
            let path = dir_entry.path();
            if !is_memory_markdown_file(&path) {
                continue;
            }
            scanned += 1;
            let Some(file_name) = path
                .file_name()
                .and_then(|name| name.to_str())
                .map(ToOwned::to_owned)
            else {
                continue;
            };

            let Ok(meta) = dir_entry.metadata() else {
                continue;
            };
            let file_size = i64::try_from(meta.len()).unwrap_or(i64::MAX);
            let mtime_nanos = file_mtime_nanos(&meta);

            seen_files.insert(file_name.clone());

            let unchanged = existing
                .get(&file_name)
                .is_some_and(|row| row.file_size == file_size && row.mtime_nanos == mtime_nanos);
            if unchanged {
                continue;
            }

            match read_markdown_file(&path) {
                Ok(parsed) => to_upsert.push((file_name, parsed, mtime_nanos, file_size)),
                Err(err) => {
                    warn!(
                        path = %path.display(),
                        error = %err,
                        "skipping unreadable memory markdown file during FTS5 sync"
                    );
                }
            }
        }
    }

    let deleted_files: Vec<(String, String)> = existing
        .iter()
        .filter(|(file_name, _)| !seen_files.contains(*file_name))
        .map(|(file_name, meta)| (file_name.clone(), meta.id.clone()))
        .collect();

    if !to_upsert.is_empty() || !deleted_files.is_empty() {
        let tx = conn.transaction()?;
        for (file_name, id) in &deleted_files {
            tx.execute(
                "DELETE FROM memories_meta WHERE file_name = ?1",
                params![file_name],
            )?;
            tx.execute("DELETE FROM notes_fts WHERE id = ?1", params![id])?;
            tx.execute(
                "DELETE FROM edges WHERE src_id = ?1 OR dst_id = ?1",
                params![id],
            )?;
            tx.execute("DELETE FROM commitments WHERE note_id = ?1", params![id])?;
        }
        for (file_name, entry, mtime_nanos, file_size) in &to_upsert {
            upsert_in_tx(&tx, file_name, entry, *mtime_nanos, *file_size)?;
        }
        tx.commit()?;
    }

    let count: i64 = conn.query_row("SELECT COUNT(*) FROM memories_meta", [], |row| row.get(0))?;
    let total = usize::try_from(count).unwrap_or(0);
    Ok((conn, total))
}

pub fn upsert_single(
    scope_dir: &Path,
    file_name: &str,
    entry: &ParsedMemoryFile,
) -> Result<Vec<Commitment>, MemoryError> {
    let mut conn = open_or_init(scope_dir)?;
    let path = scope_dir.join(file_name);
    let meta = fs::metadata(&path)?;
    let file_size = i64::try_from(meta.len()).unwrap_or(i64::MAX);
    let mtime_nanos = file_mtime_nanos(&meta);

    let tx = conn.transaction()?;
    let commitments = upsert_in_tx(&tx, file_name, entry, mtime_nanos, file_size)?;
    tx.commit()?;
    Ok(commitments)
}

pub fn delete_single(scope_dir: &Path, id: &str) -> Result<(), MemoryError> {
    let db_path = scope_dir.join(INDEX_FILE_NAME);
    if !db_path.exists() {
        return Ok(());
    }
    let mut conn = open_or_init(scope_dir)?;
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM memories_meta WHERE id = ?1", params![id])?;
    tx.execute("DELETE FROM notes_fts WHERE id = ?1", params![id])?;
    tx.execute(
        "DELETE FROM edges WHERE src_id = ?1 OR dst_id = ?1",
        params![id],
    )?;
    tx.execute("DELETE FROM commitments WHERE note_id = ?1", params![id])?;
    tx.commit()?;
    Ok(())
}

pub fn search(
    scope_dir: &Path,
    query: &str,
    limit: usize,
    max_snippet_bytes: usize,
) -> Result<Vec<IndexSearchHit>, MemoryError> {
    if limit == 0 {
        return Ok(Vec::new());
    }
    let tokens = extract_query_tokens(query);
    if tokens.is_empty() {
        return Ok(Vec::new());
    }

    let (conn, _count) = sync_from_disk(scope_dir)?;
    let and_expr = build_fts_query(&tokens, " AND ");
    let mut hits = run_fts_query(&conn, &and_expr, limit, max_snippet_bytes)?;

    if hits.is_empty() && tokens.len() > 1 {
        let or_expr = build_fts_query(&tokens, " OR ");
        hits = run_fts_query(&conn, &or_expr, limit, max_snippet_bytes)?;
    }

    Ok(hits)
}

pub fn list_commitments(
    scope_dir: &Path,
    project_id: Option<&ProjectId>,
    status: Option<CommitmentStatus>,
    include_snoozed: bool,
) -> Result<Vec<Commitment>, MemoryError> {
    if !scope_dir.exists() {
        return Ok(Vec::new());
    }
    let (conn, _count) = sync_from_disk(scope_dir)?;
    let mut stmt = conn.prepare(
        "SELECT id, note_id, project_id, text, due_at, status, snoozed_until, last_nudged_at \
         FROM commitments \
         ORDER BY CASE WHEN due_at IS NULL THEN 1 ELSE 0 END ASC, due_at ASC, id ASC",
    )?;

    let now = Utc::now();
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, Option<String>>(4)?,
            row.get::<_, String>(5)?,
            row.get::<_, Option<String>>(6)?,
            row.get::<_, Option<String>>(7)?,
        ))
    })?;

    let mut out = Vec::new();
    for row in rows {
        let (id, note_id, pid_raw, text, due_raw, status_raw, snoozed_raw, nudged_raw) = row?;
        let parsed_status =
            CommitmentStatus::parse_str(&status_raw).unwrap_or(CommitmentStatus::Open);
        let snoozed_until = snoozed_raw.as_deref().and_then(parse_opt_dt);
        let effective_status = if parsed_status == CommitmentStatus::Snoozed
            && snoozed_until.is_some_and(|until| until <= now)
        {
            CommitmentStatus::Open
        } else {
            parsed_status
        };
        let commitment = Commitment {
            id,
            note_id,
            project_id: pid_raw
                .as_deref()
                .and_then(|raw| ProjectId::from_str(raw).ok()),
            text,
            due_at: due_raw.as_deref().and_then(parse_opt_dt),
            status: effective_status,
            snoozed_until,
            last_nudged_at: nudged_raw.as_deref().and_then(parse_opt_dt),
        };
        if commitment_matches_filter(&commitment, project_id, status, include_snoozed, now) {
            out.push(commitment);
        }
    }
    Ok(out)
}

pub fn update_commitment(
    scope_dir: &Path,
    id: &str,
    action: CommitmentAction,
    snooze_days: u32,
) -> Result<Option<Commitment>, MemoryError> {
    if !scope_dir.exists() {
        return Ok(None);
    }
    let (conn, _count) = sync_from_disk(scope_dir)?;
    let existing: Option<(String, Option<String>, String, Option<String>)> = conn
        .query_row(
            "SELECT note_id, project_id, text, due_at FROM commitments WHERE id = ?1",
            params![id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;

    let Some((note_id, pid_raw, text, due_raw)) = existing else {
        return Ok(None);
    };

    let now = Utc::now();
    let (new_status, snoozed_until) = match action {
        CommitmentAction::Done => (CommitmentStatus::Done, None),
        CommitmentAction::Dismiss => (CommitmentStatus::Dismissed, None),
        CommitmentAction::Snooze => {
            let days = i64::from(snooze_days.clamp(1, 365));
            (CommitmentStatus::Snoozed, Some(now + Duration::days(days)))
        }
        _ => {
            return Err(MemoryError::InvalidInput(
                "unsupported commitment action".to_owned(),
            ));
        }
    };

    conn.execute(
        "UPDATE commitments \
         SET status = ?2, snoozed_until = ?3, last_nudged_at = ?4 \
         WHERE id = ?1",
        params![
            id,
            new_status.as_str(),
            snoozed_until.map(|dt| dt.to_rfc3339()),
            now.to_rfc3339(),
        ],
    )?;

    Ok(Some(Commitment {
        id: id.to_owned(),
        note_id,
        project_id: pid_raw
            .as_deref()
            .and_then(|raw| ProjectId::from_str(raw).ok()),
        text,
        due_at: due_raw.as_deref().and_then(parse_opt_dt),
        status: new_status,
        snoozed_until,
        last_nudged_at: Some(now),
    }))
}

fn run_fts_query(
    conn: &Connection,
    fts_expr: &str,
    limit: usize,
    max_snippet_bytes: usize,
) -> Result<Vec<IndexSearchHit>, MemoryError> {
    let limit_i64 = i64::try_from(limit).unwrap_or(i64::MAX);
    let mut stmt = conn.prepare(
        "SELECT id, bm25(notes_fts, 3.0, 2.0, 1.5, 1.0) AS rank, \
         snippet(notes_fts, 4, '[', ']', '...', 24) AS snip \
         FROM notes_fts \
         WHERE notes_fts MATCH ?1 \
         ORDER BY rank ASC, id ASC \
         LIMIT ?2",
    )?;

    let rows = stmt.query_map(params![fts_expr, limit_i64], |row| {
        let id: String = row.get(0)?;
        let raw_rank: f64 = row.get(1)?;
        let raw_snippet: String = row.get(2)?;
        Ok((id, raw_rank, raw_snippet))
    })?;

    let mut out = Vec::new();
    for row in rows {
        let (id, raw_rank, raw_snippet) = row?;
        let score = if raw_rank <= 0.0 {
            -raw_rank
        } else {
            1.0 / (1.0 + raw_rank)
        };
        let snippet = truncate_utf8(raw_snippet.trim(), max_snippet_bytes);
        out.push(IndexSearchHit { id, score, snippet });
    }
    Ok(out)
}

#[allow(clippy::too_many_lines)]
fn upsert_in_tx(
    tx: &rusqlite::Transaction<'_>,
    file_name: &str,
    entry: &ParsedMemoryFile,
    mtime_nanos: i64,
    file_size: i64,
) -> Result<Vec<Commitment>, MemoryError> {
    let tags_joined = entry.tags.join(" ");
    let topic_str = entry.topic.as_deref().unwrap_or("");
    let links_json = serde_json::to_string(&entry.links).unwrap_or_else(|_| "[]".to_owned());

    tx.execute("DELETE FROM notes_fts WHERE id = ?1", params![entry.id])?;
    tx.execute(
        "INSERT INTO notes_fts (id, title, tags, topic, content) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![entry.id, entry.title, tags_joined, topic_str, entry.content],
    )?;

    tx.execute(
        "INSERT INTO memories_meta \
         (file_name, id, title, kind, project_id, topic, tags, links_json, supersedes, source_thread_id, pinned, created_at, updated_at, mtime_nanos, file_size) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15) \
         ON CONFLICT(file_name) DO UPDATE SET \
           id = excluded.id, \
           title = excluded.title, \
           kind = excluded.kind, \
           project_id = excluded.project_id, \
           topic = excluded.topic, \
           tags = excluded.tags, \
           links_json = excluded.links_json, \
           supersedes = excluded.supersedes, \
           source_thread_id = excluded.source_thread_id, \
           pinned = excluded.pinned, \
           created_at = excluded.created_at, \
           updated_at = excluded.updated_at, \
           mtime_nanos = excluded.mtime_nanos, \
           file_size = excluded.file_size",
        params![
            file_name,
            entry.id,
            entry.title,
            entry.kind.as_str(),
            entry.project_id.as_ref().map(ProjectId::as_str),
            entry.topic.as_deref(),
            tags_joined,
            links_json,
            entry.supersedes.as_deref(),
            entry.source_thread_id.as_ref().map(agent_protocol::ThreadId::as_str),
            i64::from(entry.pinned),
            entry.created_at.to_rfc3339(),
            entry.updated_at.to_rfc3339(),
            mtime_nanos,
            file_size,
        ],
    )?;

    tx.execute("DELETE FROM edges WHERE src_id = ?1", params![entry.id])?;
    for dst in &entry.links {
        tx.execute(
            "INSERT OR REPLACE INTO edges (src_id, dst_id, kind, weight) VALUES (?1, ?2, ?3, ?4)",
            params![entry.id, dst, MemoryEdgeKind::Explicit.as_str(), 1.0_f64],
        )?;
    }
    if let Some(sup) = &entry.supersedes {
        tx.execute(
            "INSERT OR REPLACE INTO edges (src_id, dst_id, kind, weight) VALUES (?1, ?2, ?3, ?4)",
            params![entry.id, sup, MemoryEdgeKind::Supersedes.as_str(), 1.0_f64],
        )?;
    }

    let extracted = extract_commitments(entry);
    let mut existing_states: HashMap<String, (String, Option<String>, Option<String>)> =
        HashMap::new();
    {
        let mut stmt = tx.prepare(
            "SELECT id, status, snoozed_until, last_nudged_at FROM commitments WHERE note_id = ?1",
        )?;
        let rows = stmt.query_map(params![entry.id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })?;
        for row in rows {
            let (cid, st, snoozed, nudged) = row?;
            existing_states.insert(cid, (st, snoozed, nudged));
        }
    }

    tx.execute(
        "DELETE FROM commitments WHERE note_id = ?1",
        params![entry.id],
    )?;

    let mut saved_commitments = Vec::with_capacity(extracted.len());
    for mut item in extracted {
        if let Some((prev_status, prev_snoozed, prev_nudged)) = existing_states.remove(&item.id) {
            item.status =
                CommitmentStatus::parse_str(&prev_status).unwrap_or(CommitmentStatus::Open);
            item.snoozed_until = prev_snoozed.as_deref().and_then(parse_opt_dt);
            item.last_nudged_at = prev_nudged.as_deref().and_then(parse_opt_dt);
        }
        tx.execute(
            "INSERT INTO commitments \
             (id, note_id, project_id, text, due_at, status, snoozed_until, last_nudged_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                item.id,
                item.note_id,
                item.project_id.as_ref().map(ProjectId::as_str),
                item.text,
                item.due_at.map(|dt| dt.to_rfc3339()),
                item.status.as_str(),
                item.snoozed_until.map(|dt| dt.to_rfc3339()),
                item.last_nudged_at.map(|dt| dt.to_rfc3339()),
            ],
        )?;
        saved_commitments.push(item);
    }

    Ok(saved_commitments)
}

/// Only a database SQLite reports as corrupt or not a database, or one with
/// an incompatible schema version, is thrown away and rebuilt. Transient
/// failures (busy, locked, permissions, I/O) must not delete the index, which
/// also holds commitment state that cannot be recovered from the notes.
fn index_needs_rebuild(err: &MemoryError) -> bool {
    match err {
        MemoryError::Sqlite(sqlite_err) => matches!(
            sqlite_err.sqlite_error_code(),
            Some(rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase)
        ),
        MemoryError::InvalidInput(_) => true,
        _ => false,
    }
}

fn try_open_and_migrate(db_path: &Path) -> Result<Connection, MemoryError> {
    let conn = Connection::open(db_path)?;
    conn.busy_timeout(std::time::Duration::from_millis(5000))?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;\
         PRAGMA synchronous = NORMAL;\
         PRAGMA cache_size = -4000;\
         PRAGMA mmap_size = 0;\
         PRAGMA temp_store = FILE;\
         PRAGMA wal_autocheckpoint = 500;\
         CREATE TABLE IF NOT EXISTS meta (\
           key TEXT PRIMARY KEY,\
           value TEXT NOT NULL\
         );\
         CREATE TABLE IF NOT EXISTS memories_meta (\
           file_name TEXT PRIMARY KEY,\
           id TEXT NOT NULL,\
           title TEXT NOT NULL,\
           kind TEXT NOT NULL DEFAULT 'note',\
           project_id TEXT,\
           topic TEXT,\
           tags TEXT NOT NULL,\
           links_json TEXT NOT NULL DEFAULT '[]',\
           supersedes TEXT,\
           source_thread_id TEXT,\
           pinned INTEGER NOT NULL,\
           created_at TEXT NOT NULL,\
           updated_at TEXT NOT NULL,\
           mtime_nanos INTEGER NOT NULL,\
           file_size INTEGER NOT NULL\
         );\
         CREATE VIRTUAL TABLE IF NOT EXISTS notes_fts USING fts5(\
           id UNINDEXED,\
           title,\
           tags,\
           topic,\
           content,\
           tokenize='porter unicode61'\
         );\
         CREATE TABLE IF NOT EXISTS edges (\
           src_id TEXT NOT NULL,\
           dst_id TEXT NOT NULL,\
           kind TEXT NOT NULL,\
           weight REAL NOT NULL,\
           PRIMARY KEY (src_id, dst_id, kind)\
         );\
         CREATE TABLE IF NOT EXISTS commitments (\
           id TEXT PRIMARY KEY,\
           note_id TEXT NOT NULL,\
           project_id TEXT,\
           text TEXT NOT NULL,\
           due_at TEXT,\
           status TEXT NOT NULL DEFAULT 'open',\
           snoozed_until TEXT,\
           last_nudged_at TEXT\
         );\
         CREATE INDEX IF NOT EXISTS idx_commitments_proj_status_due \
           ON commitments (project_id, status, due_at);",
    )?;

    let existing_version: Option<String> = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |row| row.get(0),
        )
        .optional()?;

    match existing_version.as_deref() {
        Some(SCHEMA_VERSION) => {}
        None => {
            conn.execute(
                "INSERT INTO meta (key, value) VALUES ('schema_version', ?1)",
                params![SCHEMA_VERSION],
            )?;
        }
        Some(other) => {
            return Err(MemoryError::InvalidInput(format!(
                "unsupported memory index schema version `{other}`"
            )));
        }
    }

    Ok(conn)
}

fn remove_sqlite_files(db_path: &Path) {
    let _ = fs::remove_file(db_path);
    if let Some(name) = db_path.file_name().and_then(|n| n.to_str()) {
        let _ = fs::remove_file(db_path.with_file_name(format!("{name}-wal")));
        let _ = fs::remove_file(db_path.with_file_name(format!("{name}-shm")));
    }
}

pub(crate) fn is_memory_markdown_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if name.starts_with('.') {
        return false;
    }
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
}

fn file_mtime_nanos(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|ts| ts.duration_since(UNIX_EPOCH).ok())
        .and_then(|dur| i64::try_from(dur.as_nanos()).ok())
        .unwrap_or(0)
}

fn parse_opt_dt(raw: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(raw)
        .ok()
        .map(|dt| dt.with_timezone(&Utc))
}

fn extract_query_tokens(query: &str) -> Vec<String> {
    query
        .split(|ch: char| !ch.is_alphanumeric() && ch != '_' && ch != '-')
        .map(|tok| tok.trim_matches('-'))
        .filter(|tok| !tok.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

fn build_fts_query(tokens: &[String], joiner: &str) -> String {
    tokens
        .iter()
        .map(|tok| format!("\"{}\"*", tok.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(joiner)
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn sqlite_failure(code: std::os::raw::c_int) -> MemoryError {
        MemoryError::Sqlite(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(code),
            None,
        ))
    }

    #[test]
    fn only_corruption_or_schema_mismatch_triggers_rebuild() {
        assert!(index_needs_rebuild(&sqlite_failure(
            rusqlite::ffi::SQLITE_CORRUPT
        )));
        assert!(index_needs_rebuild(&sqlite_failure(
            rusqlite::ffi::SQLITE_NOTADB
        )));
        assert!(index_needs_rebuild(&MemoryError::InvalidInput(
            "unsupported memory index schema version `9`".to_owned()
        )));
        assert!(!index_needs_rebuild(&sqlite_failure(
            rusqlite::ffi::SQLITE_BUSY
        )));
        assert!(!index_needs_rebuild(&sqlite_failure(
            rusqlite::ffi::SQLITE_CANTOPEN
        )));
        assert!(!index_needs_rebuild(&MemoryError::Io(
            std::io::Error::other("disk")
        )));
    }

    #[test]
    fn garbage_index_file_is_rebuilt() {
        let dir = tempdir().expect("tempdir");
        fs::write(
            dir.path().join(INDEX_FILE_NAME),
            b"this is not a sqlite database, just some bytes that are long enough",
        )
        .expect("write garbage");
        let conn = open_or_init(dir.path()).expect("rebuilt index");
        let version: String = conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |row| row.get(0),
            )
            .expect("schema version");
        assert_eq!(version, SCHEMA_VERSION);
    }
}
