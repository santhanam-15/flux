use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use rusqlite::Connection;

use crate::core::errors::FluxError;

#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
}

impl Database {
    pub fn open(db_path: &Path) -> Result<Self, FluxError> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(db_path)?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;
            ",
        )?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.migrate()?;
        Ok(db)
    }

    pub fn open_in_memory() -> Result<Self, FluxError> {
        let conn = Connection::open_in_memory()?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.migrate()?;
        Ok(db)
    }

    pub fn with_conn<F, T>(&self, f: F) -> Result<T, FluxError>
    where
        F: FnOnce(&Connection) -> Result<T, FluxError>,
    {
        let guard = self
            .conn
            .lock()
            .map_err(|e| FluxError::Database(format!("DB mutex poisoned: {e}")))?;
        f(&guard)
    }

    fn migrate(&self) -> Result<(), FluxError> {
        self.with_conn(|conn| {
            conn.execute_batch(
                "
                CREATE TABLE IF NOT EXISTS settings (
                    key TEXT PRIMARY KEY,
                    value TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS download_jobs (
                    id TEXT PRIMARY KEY,
                    url TEXT NOT NULL,
                    media_id TEXT,
                    title TEXT NOT NULL,
                    media_mode TEXT NOT NULL,
                    format_id TEXT NOT NULL,
                    quality_label TEXT NOT NULL,
                    format_ext TEXT NOT NULL,
                    estimated_size INTEGER,
                    subtitles_enabled INTEGER NOT NULL,
                    subtitle_language TEXT NOT NULL,
                    subtitle_type TEXT NOT NULL,
                    save_path TEXT NOT NULL,
                    output_path TEXT,
                    file_hash TEXT,
                    status TEXT NOT NULL,
                    progress REAL NOT NULL DEFAULT 0.0,
                    speed_bytes_per_sec INTEGER NOT NULL DEFAULT 0,
                    priority INTEGER NOT NULL DEFAULT 0,
                    error_message TEXT,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    playlist_id TEXT,
                    playlist_title TEXT,
                    thumbnail_url TEXT
                );

                CREATE TABLE IF NOT EXISTS library_entries (
                    id TEXT PRIMARY KEY,
                    title TEXT NOT NULL,
                    format TEXT NOT NULL,
                    file_size INTEGER NOT NULL,
                    file_path TEXT NOT NULL,
                    file_hash TEXT,
                    completed_at TEXT NOT NULL,
                    thumbnail_url TEXT,
                    url TEXT,
                    format_id TEXT,
                    quality_label TEXT,
                    format_ext TEXT,
                    save_path TEXT
                );
                ",
            )?;
            let _ = conn.execute("ALTER TABLE download_jobs ADD COLUMN playlist_id TEXT", []);
            let _ = conn.execute("ALTER TABLE download_jobs ADD COLUMN playlist_title TEXT", []);
            let _ = conn.execute("ALTER TABLE download_jobs ADD COLUMN thumbnail_url TEXT", []);
            let _ = conn.execute("ALTER TABLE library_entries ADD COLUMN thumbnail_url TEXT", []);
            let _ = conn.execute("ALTER TABLE library_entries ADD COLUMN url TEXT", []);
            let _ = conn.execute("ALTER TABLE library_entries ADD COLUMN format_id TEXT", []);
            let _ = conn.execute("ALTER TABLE library_entries ADD COLUMN quality_label TEXT", []);
            let _ = conn.execute("ALTER TABLE library_entries ADD COLUMN format_ext TEXT", []);
            let _ = conn.execute("ALTER TABLE library_entries ADD COLUMN save_path TEXT", []);
            Ok(())
        })
    }
}

pub fn default_db_path(app_data_dir: PathBuf) -> PathBuf {
    app_data_dir.join("flux.db")
}
