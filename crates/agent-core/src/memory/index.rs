use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

use rusqlite::{Connection, OptionalExtension, params};
use tracing::warn;

use crate::memory::error::MemoryError;
use crate::memory::markdown::{ParsedMemoryFile, read_markdown_file, truncate_utf8};

pub const INDEX_FILE_NAME: &str = "index.sqlite";
pub const DEFAULT_MAX_SNIPPET_BYTES: usize = 512;
pub const MAX_MEMORY_FILES: usize = 2000;
const SCHEMA_VERSION: &str = "1";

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

/// Open (or recreate if corrupted/incompatible) the per-scope SQLite FTS5 index.
pub fn open_or_init(scope_dir: &Path) -> Result<Connection, MemoryError> {
    fs::create_dir_all(scope_dir)?;
    let db_path = scope_dir.join(INDEX_FILE_NAME);

    match try_open_and_migrate(&db_path) {
        Ok(conn) => Ok(conn),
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

/// Drop and rebuild the per-scope FTS5 index completely from Markdown files on disk.
pub fn rebuild(scope_dir: &Path) -> Result<usize, MemoryError> {
    fs::create_dir_all(scope_dir)?;
    let db_path = scope_dir.join(INDEX_FILE_NAME);
    remove_sqlite_files(&db_path);
    let (_conn, count) = sync_from_disk(scope_dir)?;
    Ok(count)
}

/// Synchronize `index.sqlite` against all `*.md` files in `scope_dir`.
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
            tx.execute("DELETE FROM memories_fts WHERE id = ?1", params![id])?;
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

/// Upsert a single entry into `index.sqlite` after saving its Markdown file.
pub fn upsert_single(
    scope_dir: &Path,
    file_name: &str,
    entry: &ParsedMemoryFile,
) -> Result<(), MemoryError> {
    let mut conn = open_or_init(scope_dir)?;
    let path = scope_dir.join(file_name);
    let meta = fs::metadata(&path)?;
    let file_size = i64::try_from(meta.len()).unwrap_or(i64::MAX);
    let mtime_nanos = file_mtime_nanos(&meta);

    let tx = conn.transaction()?;
    upsert_in_tx(&tx, file_name, entry, mtime_nanos, file_size)?;
    tx.commit()?;
    Ok(())
}

/// Remove a single entry by ID from `index.sqlite`.
pub fn delete_single(scope_dir: &Path, id: &str) -> Result<(), MemoryError> {
    let db_path = scope_dir.join(INDEX_FILE_NAME);
    if !db_path.exists() {
        return Ok(());
    }
    let mut conn = open_or_init(scope_dir)?;
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM memories_meta WHERE id = ?1", params![id])?;
    tx.execute("DELETE FROM memories_fts WHERE id = ?1", params![id])?;
    tx.commit()?;
    Ok(())
}

/// Search the scope's FTS5 index after auto-syncing with Markdown files on disk.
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

fn run_fts_query(
    conn: &Connection,
    fts_expr: &str,
    limit: usize,
    max_snippet_bytes: usize,
) -> Result<Vec<IndexSearchHit>, MemoryError> {
    let limit_i64 = i64::try_from(limit).unwrap_or(i64::MAX);
    let mut stmt = conn.prepare(
        "SELECT id, bm25(memories_fts, 3.0, 2.0, 1.0) AS rank, \
         snippet(memories_fts, 3, '[', ']', '...', 24) AS snip \
         FROM memories_fts \
         WHERE memories_fts MATCH ?1 \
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

fn upsert_in_tx(
    tx: &rusqlite::Transaction<'_>,
    file_name: &str,
    entry: &ParsedMemoryFile,
    mtime_nanos: i64,
    file_size: i64,
) -> Result<(), MemoryError> {
    let tags_joined = entry.tags.join(" ");
    tx.execute("DELETE FROM memories_fts WHERE id = ?1", params![entry.id])?;
    tx.execute(
        "INSERT INTO memories_fts (id, title, tags, content) VALUES (?1, ?2, ?3, ?4)",
        params![entry.id, entry.title, tags_joined, entry.content],
    )?;
    tx.execute(
        "INSERT INTO memories_meta \
         (file_name, id, title, tags, pinned, created_at, updated_at, mtime_nanos, file_size) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) \
         ON CONFLICT(file_name) DO UPDATE SET \
           id = excluded.id, \
           title = excluded.title, \
           tags = excluded.tags, \
           pinned = excluded.pinned, \
           created_at = excluded.created_at, \
           updated_at = excluded.updated_at, \
           mtime_nanos = excluded.mtime_nanos, \
           file_size = excluded.file_size",
        params![
            file_name,
            entry.id,
            entry.title,
            tags_joined,
            i64::from(entry.pinned),
            entry.created_at.to_rfc3339(),
            entry.updated_at.to_rfc3339(),
            mtime_nanos,
            file_size,
        ],
    )?;
    Ok(())
}

fn try_open_and_migrate(db_path: &Path) -> Result<Connection, MemoryError> {
    let conn = Connection::open(db_path)?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;\
         PRAGMA synchronous = NORMAL;\
         PRAGMA busy_timeout = 5000;\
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
           tags TEXT NOT NULL,\
           pinned INTEGER NOT NULL,\
           created_at TEXT NOT NULL,\
           updated_at TEXT NOT NULL,\
           mtime_nanos INTEGER NOT NULL,\
           file_size INTEGER NOT NULL\
         );\
         CREATE VIRTUAL TABLE IF NOT EXISTS memories_fts USING fts5(\
           id UNINDEXED,\
           title,\
           tags,\
           content,\
           tokenize='porter unicode61'\
         );",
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
        .map(|tok| {
            let escaped = tok.replace('"', "\"\"");
            format!("\"{escaped}\"*")
        })
        .collect::<Vec<_>>()
        .join(joiner)
}
