//! Local SQLite storage: the persistent queue (for crash recovery) and the
//! download history. Clearing history never touches the user's files.

use crate::job::{JobId, JobSnapshot, JobSpec, JobState, JobStatus};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const SCHEMA_VERSION: i32 = 1;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("stored data is corrupt: {0}")]
    Json(#[from] serde_json::Error),
    #[error("database lock poisoned")]
    Poisoned,
}

pub type Result<T> = std::result::Result<T, StoreError>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: i64,
    pub title: String,
    pub url: String,
    pub source: String,
    pub dedupe_key: String,
    pub file_path: Option<PathBuf>,
    pub file_size: Option<u64>,
    pub format: String,
    pub status: String,
    pub error: Option<String>,
    pub finished_at: i64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct HistoryFilter {
    pub text: String,
    pub source: Option<String>,
    /// Only entries finished at/after this unix timestamp.
    pub since: Option<i64>,
    pub limit: u32,
}

#[derive(Clone)]
pub struct Store {
    conn: Arc<Mutex<Connection>>,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        Self::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let version: i32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version < 1 {
            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS jobs (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    position INTEGER NOT NULL,
                    spec TEXT NOT NULL,
                    state TEXT NOT NULL,
                    status TEXT NOT NULL,
                    dedupe_key TEXT NOT NULL,
                    updated_at INTEGER NOT NULL
                );
                CREATE INDEX IF NOT EXISTS jobs_dedupe ON jobs(dedupe_key);
                CREATE TABLE IF NOT EXISTS history (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    job_id INTEGER,
                    title TEXT NOT NULL,
                    url TEXT NOT NULL,
                    source TEXT NOT NULL,
                    dedupe_key TEXT NOT NULL,
                    file_path TEXT,
                    file_size INTEGER,
                    format TEXT NOT NULL,
                    status TEXT NOT NULL,
                    error TEXT,
                    finished_at INTEGER NOT NULL
                );
                CREATE INDEX IF NOT EXISTS history_finished ON history(finished_at);
                CREATE INDEX IF NOT EXISTS history_dedupe ON history(dedupe_key);",
            )?;
        }
        if version < SCHEMA_VERSION {
            conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        }
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    fn with<T>(&self, f: impl FnOnce(&mut Connection) -> Result<T>) -> Result<T> {
        let mut guard = self.conn.lock().map_err(|_| StoreError::Poisoned)?;
        f(&mut guard)
    }

    // ---- jobs -------------------------------------------------------------

    pub fn insert_job(&self, spec: &JobSpec, status: &JobStatus) -> Result<(JobId, i64)> {
        let spec_json = serde_json::to_string(spec)?;
        let status_json = serde_json::to_string(status)?;
        self.with(|c| {
            let pos: i64 = c.query_row("SELECT COALESCE(MAX(position), 0) + 1 FROM jobs", [], |r| r.get(0))?;
            c.execute(
                "INSERT INTO jobs (position, spec, state, status, dedupe_key, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![pos, spec_json, status.state.as_str(), status_json, spec.dedupe_key, crate::job::now_ts()],
            )?;
            Ok((c.last_insert_rowid(), pos))
        })
    }

    pub fn update_status(&self, id: JobId, status: &JobStatus) -> Result<()> {
        let json = serde_json::to_string(status)?;
        self.with(|c| {
            c.execute(
                "UPDATE jobs SET state = ?2, status = ?3, updated_at = ?4 WHERE id = ?1",
                params![id, status.state.as_str(), json, crate::job::now_ts()],
            )?;
            Ok(())
        })
    }

    pub fn set_position(&self, id: JobId, position: i64) -> Result<()> {
        self.with(|c| {
            c.execute(
                "UPDATE jobs SET position = ?2 WHERE id = ?1",
                params![id, position],
            )?;
            Ok(())
        })
    }

    pub fn delete_job(&self, id: JobId) -> Result<()> {
        self.with(|c| {
            c.execute("DELETE FROM jobs WHERE id = ?1", params![id])?;
            Ok(())
        })
    }

    /// Loads all jobs. Rows that fail to decode (e.g. written by a newer
    /// version) are skipped and logged rather than aborting startup.
    pub fn load_jobs(&self) -> Result<Vec<JobSnapshot>> {
        self.with(|c| {
            let mut stmt = c.prepare("SELECT id, position, spec, status FROM jobs ORDER BY position")?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })?;
            let mut out = Vec::new();
            for row in rows {
                let (id, position, spec, status) = row?;
                match (
                    serde_json::from_str::<JobSpec>(&spec),
                    serde_json::from_str::<JobStatus>(&status),
                ) {
                    (Ok(spec), Ok(status)) => out.push(JobSnapshot {
                        id,
                        position,
                        spec: Arc::new(spec),
                        status,
                    }),
                    (Err(e), _) | (_, Err(e)) => tracing::warn!(job = id, "skipping unreadable job row: {e}"),
                }
            }
            Ok(out)
        })
    }

    /// Whether a non-finished job with this key exists.
    pub fn job_with_key(&self, key: &str) -> Result<Option<(JobId, JobState)>> {
        self.with(|c| {
            let row = c
                .query_row(
                    "SELECT id, state FROM jobs WHERE dedupe_key = ?1 AND state NOT IN ('completed','failed','cancelled') LIMIT 1",
                    params![key],
                    |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
                )
                .optional()?;
            Ok(row.and_then(|(id, s)| JobState::parse(&s).map(|st| (id, st))))
        })
    }

    // ---- history ----------------------------------------------------------

    pub fn add_history(&self, job_id: Option<JobId>, e: &HistoryEntry) -> Result<i64> {
        self.with(|c| {
            c.execute(
                "INSERT INTO history (job_id, title, url, source, dedupe_key, file_path, file_size, format, status, error, finished_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    job_id,
                    e.title,
                    e.url,
                    e.source,
                    e.dedupe_key,
                    e.file_path.as_ref().map(|p| p.to_string_lossy().into_owned()),
                    e.file_size.map(|s| s as i64),
                    e.format,
                    e.status,
                    e.error,
                    e.finished_at
                ],
            )?;
            Ok(c.last_insert_rowid())
        })
    }

    pub fn query_history(&self, f: &HistoryFilter) -> Result<Vec<HistoryEntry>> {
        let like = format!("%{}%", escape_like(f.text.trim()));
        let limit = if f.limit == 0 { 500 } else { f.limit.min(5000) };
        self.with(|c| {
            let mut stmt = c.prepare(
                "SELECT id, title, url, source, dedupe_key, file_path, file_size, format, status, error, finished_at
                 FROM history
                 WHERE (?1 = '%%' OR title LIKE ?1 ESCAPE '\\' OR url LIKE ?1 ESCAPE '\\')
                   AND (?2 IS NULL OR source = ?2)
                   AND (?3 IS NULL OR finished_at >= ?3)
                 ORDER BY finished_at DESC, id DESC
                 LIMIT ?4",
            )?;
            let rows = stmt.query_map(params![like, f.source, f.since, limit], |r| {
                Ok(HistoryEntry {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    url: r.get(2)?,
                    source: r.get(3)?,
                    dedupe_key: r.get(4)?,
                    file_path: r.get::<_, Option<String>>(5)?.map(PathBuf::from),
                    file_size: r.get::<_, Option<i64>>(6)?.map(|s| s.max(0) as u64),
                    format: r.get(7)?,
                    status: r.get(8)?,
                    error: r.get(9)?,
                    finished_at: r.get(10)?,
                })
            })?;
            Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
        })
    }

    /// Most recent successful download with this key.
    pub fn completed_with_key(&self, key: &str) -> Result<Option<HistoryEntry>> {
        let mut v = self.query_history(&HistoryFilter::default())?;
        v.retain(|e| e.dedupe_key == key && e.status == "completed");
        Ok(v.into_iter().next())
    }

    pub fn history_sources(&self) -> Result<Vec<String>> {
        self.with(|c| {
            let mut stmt = c.prepare("SELECT DISTINCT source FROM history ORDER BY source")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
        })
    }

    pub fn delete_history(&self, id: i64) -> Result<()> {
        self.with(|c| {
            c.execute("DELETE FROM history WHERE id = ?1", params![id])?;
            Ok(())
        })
    }

    /// Removes history entries only — downloaded files are never deleted.
    pub fn clear_history(&self) -> Result<()> {
        self.with(|c| {
            c.execute("DELETE FROM history", [])?;
            Ok(())
        })
    }
}

fn escape_like(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if matches!(ch, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::job::{ConvertTarget, JobKind};
    use embergrab_core::media::Container;

    fn spec(key: &str) -> JobSpec {
        JobSpec {
            kind: JobKind::Convert {
                input: PathBuf::from("C:/x.webm"),
                target: ConvertTarget::Video(Container::Mp4),
            },
            url: "C:/x.webm".into(),
            title: "x".into(),
            source_id: "local".into(),
            source_name: "Local file".into(),
            thumbnail: None,
            output_dir: PathBuf::from("C:/out"),
            playlist: None,
            number_in_playlist: false,
            dedupe_key: key.into(),
        }
    }

    fn entry(title: &str, source: &str, at: i64) -> HistoryEntry {
        HistoryEntry {
            id: 0,
            title: title.into(),
            url: format!("https://example.com/{title}"),
            source: source.into(),
            dedupe_key: title.into(),
            file_path: Some(PathBuf::from(format!("C:/dl/{title}.mp4"))),
            file_size: Some(10),
            format: "MP4".into(),
            status: "completed".into(),
            error: None,
            finished_at: at,
        }
    }

    #[test]
    fn job_roundtrip_and_recovery() {
        let s = Store::open_in_memory().expect("open");
        let (a, pa) = s.insert_job(&spec("a"), &JobStatus::new(1)).expect("insert");
        let (b, pb) = s.insert_job(&spec("b"), &JobStatus::new(2)).expect("insert");
        assert!(pb > pa);
        let mut st = JobStatus::new(1);
        st.state = JobState::Downloading;
        s.update_status(a, &st).expect("update");
        let jobs = s.load_jobs().expect("load");
        assert_eq!(jobs.len(), 2);
        assert_eq!(jobs[0].status.state, JobState::Downloading);
        assert_eq!(s.job_with_key("a").expect("q"), Some((a, JobState::Downloading)));
        s.set_position(b, 0).expect("pos");
        assert_eq!(s.load_jobs().expect("load")[0].id, b);
        s.delete_job(a).expect("del");
        assert_eq!(s.job_with_key("a").expect("q"), None);
    }

    #[test]
    fn corrupt_rows_are_skipped() {
        let s = Store::open_in_memory().expect("open");
        s.insert_job(&spec("a"), &JobStatus::new(1)).expect("insert");
        s.with(|c| {
            c.execute("INSERT INTO jobs (position, spec, state, status, dedupe_key, updated_at) VALUES (9, '{bad', 'queued', '{}', 'k', 0)", [])?;
            Ok(())
        })
        .expect("raw insert");
        assert_eq!(s.load_jobs().expect("load").len(), 1);
    }

    #[test]
    fn history_search_and_filters() {
        let s = Store::open_in_memory().expect("open");
        s.add_history(None, &entry("Big Buck Bunny", "YouTube", 100))
            .expect("add");
        s.add_history(None, &entry("Sintel", "Vimeo", 200)).expect("add");
        s.add_history(None, &entry("100%_real", "YouTube", 300))
            .expect("add");
        let all = s.query_history(&HistoryFilter::default()).expect("q");
        assert_eq!(
            all.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(),
            vec!["100%_real", "Sintel", "Big Buck Bunny"]
        );
        let q = |text: &str, source: Option<&str>, since: Option<i64>| {
            s.query_history(&HistoryFilter {
                text: text.into(),
                source: source.map(Into::into),
                since,
                limit: 0,
            })
            .expect("q")
            .len()
        };
        assert_eq!(q("bunny", None, None), 1);
        assert_eq!(q("", Some("YouTube"), None), 2);
        assert_eq!(q("", None, Some(150)), 2);
        // LIKE wildcards in user input are literal
        assert_eq!(q("%", None, None), 1);
        assert_eq!(q("_", None, None), 1);
        assert_eq!(
            s.history_sources().expect("src"),
            vec!["Vimeo".to_string(), "YouTube".to_string()]
        );
        assert!(s.completed_with_key("Sintel").expect("k").is_some());
        let id = all[0].id;
        s.delete_history(id).expect("del");
        s.clear_history().expect("clear");
        assert!(s.query_history(&HistoryFilter::default()).expect("q").is_empty());
    }

    #[test]
    fn reopen_keeps_data() {
        let dir = tempfile::tempdir().expect("tmp");
        let p = dir.path().join("db.sqlite3");
        {
            let s = Store::open(&p).expect("open");
            s.add_history(None, &entry("A", "YouTube", 1)).expect("add");
        }
        let s = Store::open(&p).expect("reopen");
        assert_eq!(s.query_history(&HistoryFilter::default()).expect("q").len(), 1);
    }
}
