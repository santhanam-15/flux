use chrono::Utc;
use rusqlite::{params, OptionalExtension, Row};

use crate::core::errors::FluxError;
use crate::core::models::{DownloadJob, JobStatus};
use crate::storage::database::Database;

fn row_to_job(row: &Row) -> rusqlite::Result<DownloadJob> {
    let status_str: String = row.get("status")?;
    let sub_int: i64 = row.get("subtitles_enabled")?;
    let est_size: Option<i64> = row.get("estimated_size")?;
    let speed: i64 = row.get("speed_bytes_per_sec")?;

    Ok(DownloadJob {
        id: row.get("id")?,
        url: row.get("url")?,
        media_id: row.get("media_id")?,
        title: row.get("title")?,
        media_mode: row.get("media_mode")?,
        format_id: row.get("format_id")?,
        quality_label: row.get("quality_label")?,
        format_ext: row.get("format_ext")?,
        estimated_size: est_size.map(|v| v.max(0) as u64),
        subtitles_enabled: sub_int != 0,
        subtitle_mode: if sub_int != 0 {
            "separate".to_string()
        } else {
            "off".to_string()
        },
        subtitle_language: row.get("subtitle_language")?,
        subtitle_type: row.get("subtitle_type")?,
        save_path: row.get("save_path")?,
        output_path: row.get("output_path")?,
        file_hash: row.get("file_hash")?,
        status: JobStatus::from_str(&status_str),
        progress: row.get("progress")?,
        speed_bytes_per_sec: speed.max(0) as u64,
        priority: row.get("priority")?,
        error_message: row.get("error_message")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
        playlist_id: row.get("playlist_id").ok().flatten(),
        playlist_title: row.get("playlist_title").ok().flatten(),
        thumbnail_url: row.get("thumbnail_url").ok().flatten(),
        status_detail: None,
        attempt: 0,
        max_attempts: 6,
        retry_in_secs: None,
        audio_format_id: None,
        audio_label: None,
        ceiling_height: None,
        container: None,
    })
}

pub fn insert_job(db: &Database, job: &DownloadJob) -> Result<(), FluxError> {
    db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO download_jobs (
                id, url, media_id, title, media_mode, format_id, quality_label,
                format_ext, estimated_size, subtitles_enabled, subtitle_language,
                subtitle_type, save_path, output_path, file_hash, status, progress,
                speed_bytes_per_sec, priority, error_message, created_at, updated_at,
                playlist_id, playlist_title, thumbnail_url
            ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7,
                ?8, ?9, ?10, ?11,
                ?12, ?13, ?14, ?15, ?16, ?17,
                ?18, ?19, ?20, ?21, ?22,
                ?23, ?24, ?25
            )",
            params![
                job.id,
                job.url,
                job.media_id,
                job.title,
                job.media_mode,
                job.format_id,
                job.quality_label,
                job.format_ext,
                job.estimated_size.map(|v| v as i64),
                if job.subtitles_enabled { 1 } else { 0 },
                job.subtitle_language,
                job.subtitle_type,
                job.save_path,
                job.output_path,
                job.file_hash,
                job.status.as_str(),
                job.progress,
                job.speed_bytes_per_sec as i64,
                job.priority,
                job.error_message,
                job.created_at,
                job.updated_at,
                job.playlist_id,
                job.playlist_title,
                job.thumbnail_url,
            ],
        )?;
        Ok(())
    })
}

pub fn update_job(db: &Database, job: &DownloadJob) -> Result<(), FluxError> {
    db.with_conn(|conn| {
        conn.execute(
            "UPDATE download_jobs SET
                output_path = ?2,
                file_hash = ?3,
                status = ?4,
                progress = ?5,
                speed_bytes_per_sec = ?6,
                priority = ?7,
                error_message = ?8,
                updated_at = ?9
             WHERE id = ?1",
            params![
                job.id,
                job.output_path,
                job.file_hash,
                job.status.as_str(),
                job.progress,
                job.speed_bytes_per_sec as i64,
                job.priority,
                job.error_message,
                Utc::now().to_rfc3339(),
            ],
        )?;
        Ok(())
    })
}

pub fn get_job(db: &Database, id: &str) -> Result<Option<DownloadJob>, FluxError> {
    db.with_conn(|conn| {
        let mut stmt = conn.prepare("SELECT * FROM download_jobs WHERE id = ?1")?;
        let job = stmt.query_row([id], row_to_job).optional()?;
        Ok(job)
    })
}

pub fn list_jobs(db: &Database) -> Result<Vec<DownloadJob>, FluxError> {
    db.with_conn(|conn| {
        let mut stmt = conn.prepare(
            "SELECT * FROM download_jobs ORDER BY priority DESC, created_at DESC",
        )?;
        let rows = stmt.query_map([], row_to_job)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    })
}

pub fn delete_job(db: &Database, id: &str) -> Result<(), FluxError> {
    db.with_conn(|conn| {
        conn.execute("DELETE FROM download_jobs WHERE id = ?1", [id])?;
        Ok(())
    })
}

pub fn clear_completed_jobs(db: &Database) -> Result<u64, FluxError> {
    db.with_conn(|conn| {
        let affected = conn.execute(
            "DELETE FROM download_jobs WHERE status IN ('Completed', 'Cancelled')",
            [],
        )?;
        Ok(affected as u64)
    })
}

pub fn find_duplicate(
    db: &Database,
    url: &str,
    media_id: Option<&str>,
    format_id: &str,
) -> Result<Option<DownloadJob>, FluxError> {
    db.with_conn(|conn| {
        let mut stmt = conn.prepare(
            "SELECT * FROM download_jobs
             WHERE (url = ?1 OR (?2 IS NOT NULL AND media_id = ?2))
               AND format_id = ?3
               AND status NOT IN ('Cancelled', 'Failed')
             LIMIT 1",
        )?;
        let found = stmt.query_row(params![url, media_id, format_id], row_to_job).optional()?;
        Ok(found)
    })
}

/// Recover jobs left in active states from an unexpected shutdown.
pub fn recover_interrupted_jobs(db: &Database) -> Result<usize, FluxError> {
    db.with_conn(|conn| {
        let now = Utc::now().to_rfc3339();
        let count = conn.execute(
            "UPDATE download_jobs
             SET status = 'Paused', speed_bytes_per_sec = 0, updated_at = ?1
             WHERE status IN ('Extracting', 'Downloading', 'Processing')",
            [now],
        )?;
        Ok(count)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::models::AppSettings;
    use crate::storage::settings as settings_store;

    fn sample_job(id: &str, status: JobStatus) -> DownloadJob {
        let now = Utc::now().to_rfc3339();
        DownloadJob {
            id: id.into(),
            url: "https://example.com/v".into(),
            media_id: Some("vid1".into()),
            title: "Sample".into(),
            media_mode: "video".into(),
            format_id: "137+140".into(),
            quality_label: "1080p".into(),
            format_ext: "mp4".into(),
            estimated_size: Some(1024),
            subtitles_enabled: false,
            subtitle_mode: "off".into(),
            subtitle_language: "en".into(),
            subtitle_type: "both".into(),
            save_path: r"C:\Downloads".into(),
            output_path: None,
            file_hash: None,
            status,
            progress: 0.0,
            speed_bytes_per_sec: 0,
            priority: 0,
            error_message: None,
            created_at: now.clone(),
            updated_at: now,
            playlist_id: None,
            playlist_title: None,
            thumbnail_url: None,
            status_detail: None,
        }
    }

    #[test]
    fn sqlite_jobs_and_recovery_work() {
        let db = Database::open_in_memory().unwrap();
        let settings = settings_store::load_settings(&db).unwrap();
        assert_eq!(settings.parallel_downloads, AppSettings::default().parallel_downloads);

        let j1 = sample_job("j1", JobStatus::Downloading);
        insert_job(&db, &j1).unwrap();
        assert!(find_duplicate(&db, "https://example.com/v", Some("vid1"), "137+140")
            .unwrap()
            .is_some());

        let recovered = recover_interrupted_jobs(&db).unwrap();
        assert_eq!(recovered, 1);
        let reloaded = get_job(&db, "j1").unwrap().unwrap();
        assert_eq!(reloaded.status, JobStatus::Paused);
    }
}

