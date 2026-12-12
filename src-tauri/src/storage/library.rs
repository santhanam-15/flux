use std::path::Path;
use rusqlite::params;

use crate::core::errors::FluxError;
use crate::core::models::LibraryEntry;
use crate::storage::database::Database;

pub fn insert_library_entry(db: &Database, entry: &LibraryEntry, limit: u32) -> Result<(), FluxError> {
    let clamped = limit.clamp(10, 1000) as i64;
    db.with_conn(|conn| {
        conn.execute(
            "INSERT OR REPLACE INTO library_entries
             (id, title, format, file_size, file_path, file_hash, completed_at,
              thumbnail_url, url, format_id, quality_label, format_ext, save_path)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                entry.id,
                entry.title,
                entry.format,
                entry.file_size as i64,
                entry.file_path,
                entry.file_hash,
                entry.completed_at,
                entry.thumbnail_url,
                entry.url,
                entry.format_id,
                entry.quality_label,
                entry.format_ext,
                entry.save_path,
            ],
        )?;
        conn.execute(
            "DELETE FROM library_entries
             WHERE id NOT IN (
                 SELECT id FROM library_entries ORDER BY completed_at DESC LIMIT ?1
             )",
            params![clamped],
        )?;
        Ok(())
    })
}

pub fn prune_library_entries(db: &Database, limit: u32) -> Result<(), FluxError> {
    let clamped = limit.clamp(10, 1000) as i64;
    db.with_conn(|conn| {
        conn.execute(
            "DELETE FROM library_entries
             WHERE id NOT IN (
                 SELECT id FROM library_entries ORDER BY completed_at DESC LIMIT ?1
             )",
            params![clamped],
        )?;
        Ok(())
    })
}

pub fn clear_library_entries(db: &Database) -> Result<u64, FluxError> {
    db.with_conn(|conn| {
        let deleted = conn.execute("DELETE FROM library_entries", [])?;
        Ok(deleted as u64)
    })
}

pub fn list_library_entries(db: &Database, limit: u32) -> Result<Vec<LibraryEntry>, FluxError> {
    let clamped = limit.clamp(10, 1000) as i64;
    db.with_conn(|conn| {
        let mut stmt = conn.prepare(
            "SELECT id, title, format, file_size, file_path, file_hash, completed_at,
                    thumbnail_url, url, format_id, quality_label, format_ext, save_path
             FROM library_entries
             ORDER BY completed_at DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![clamped], |row| {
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
                thumbnail_url: row.get(7).ok().flatten(),
                url: row.get(8).ok().flatten(),
                format_id: row.get(9).ok().flatten(),
                quality_label: row.get(10).ok().flatten(),
                format_ext: row.get(11).ok().flatten(),
                save_path: row.get(12).ok().flatten(),
            })
        })?;

        let mut entries = Vec::new();
        for r in rows {
            entries.push(r?);
        }
        Ok(entries)
    })
}
