use std::path::Path;
use rusqlite::params;

use crate::core::errors::FluxError;
use crate::core::models::LibraryEntry;
use crate::storage::database::Database;

pub fn insert_library_entry(db: &Database, entry: &LibraryEntry) -> Result<(), FluxError> {
    db.with_conn(|conn| {
        conn.execute(
            "INSERT OR REPLACE INTO library_entries
             (id, title, format, file_size, file_path, file_hash, completed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                entry.id,
                entry.title,
                entry.format,
                entry.file_size as i64,
                entry.file_path,
                entry.file_hash,
                entry.completed_at,
            ],
        )?;
        Ok(())
    })
}

pub fn list_library_entries(db: &Database) -> Result<Vec<LibraryEntry>, FluxError> {
    db.with_conn(|conn| {
        let mut stmt = conn.prepare(
            "SELECT id, title, format, file_size, file_path, file_hash, completed_at
             FROM library_entries
             ORDER BY completed_at DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            let file_path: String = row.get(4)?;
            let exists = Path::new(&file_path).is_file();
            let size: i64 = row.get(3)?;
            Ok(LibraryEntry {
                id: row.get(0)?,
                title: row.get(1)?,
                format: row.get(2)?,
                file_size: size.max(0) as u64,
                file_path,
                file_hash: row.get(5)?,
                exists,
                completed_at: row.get(6)?,
            })
        })?;

        let mut entries = Vec::new();
        for r in rows {
            entries.push(r?);
        }
        Ok(entries)
    })
}
