use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use chrono::Utc;
use tauri::AppHandle;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::{Mutex, Notify};
use uuid::Uuid;

use crate::core::errors::FluxError;
use crate::core::events::{emit, names};
use crate::core::models::{DownloadJob, DownloadRequest, JobStatus, LibraryEntry};
use crate::core::validation::{
    apply_no_window_tokio, sanitize_filename, validate_http_url, validate_save_directory,
};
use crate::downloader::progress::parse_progress_line;
use crate::downloader::retry::compute_file_sha256;
use crate::media::ffmpeg::locate_ffmpeg;
use crate::media::subtitles::build_ytdlp_subtitle_args;
use crate::network::bandwidth::BandwidthManager;
use crate::storage::database::Database;
use crate::storage::{jobs as job_store, library as lib_store, settings as settings_store};

enum ControlSignal {
    Pause,
    Cancel,
}

#[derive(Clone)]
pub struct DownloadManager {
    db: Database,
    bandwidth: BandwidthManager,
    ytdlp_bin: String,
    active_signals: Arc<Mutex<HashMap<String, tokio::sync::oneshot::Sender<ControlSignal>>>>,
    scheduler_notify: Arc<Notify>,
    max_parallel: Arc<Mutex<usize>>,
}

impl DownloadManager {
    pub fn new(
        db: Database,
        bandwidth: BandwidthManager,
        ytdlp_bin: String,
        initial_parallel: u8,
    ) -> Self {
        Self {
            db,
            bandwidth,
            ytdlp_bin,
            active_signals: Arc::new(Mutex::new(HashMap::new())),
            scheduler_notify: Arc::new(Notify::new()),
            max_parallel: Arc::new(Mutex::new(initial_parallel.max(1) as usize)),
        }
    }

    pub async fn set_max_parallel(&self, count: u8) {
        *self.max_parallel.lock().await = count.max(1) as usize;
        self.scheduler_notify.notify_one();
    }

    pub fn spawn_scheduler(&self, app: AppHandle) {
        let mgr = self.clone();
        tauri::async_runtime::spawn(async move {
            loop {
                mgr.schedule_next(&app).await;
                mgr.scheduler_notify.notified().await;
            }
        });
    }

    async fn schedule_next(&self, app: &AppHandle) {
        let max_slots = *self.max_parallel.lock().await;
        let current_active = self.active_signals.lock().await.len();
        if current_active >= max_slots {
            return;
        }

        let jobs = match job_store::list_jobs(&self.db) {
            Ok(j) => j,
            Err(_) => return,
        };

        let available_slots = max_slots - current_active;
        let queued: Vec<DownloadJob> = jobs
            .into_iter()
            .filter(|j| j.status == JobStatus::Queued)
            .take(available_slots)
            .collect();

        for job in queued {
            self.start_job_worker(app.clone(), job).await;
        }
    }

    pub async fn enqueue_job(
        &self,
        app: &AppHandle,
        req: DownloadRequest,
        immediate: bool,
    ) -> Result<DownloadJob, FluxError> {
        let url = validate_http_url(&req.url)?;
        let save_dir = validate_save_directory(&req.save_path)?;

        let settings = settings_store::load_settings(&self.db)?;
        if settings.duplicate_warning {
            if let Some(existing) = job_store::find_duplicate(
                &self.db,
                url.as_str(),
                req.media_id.as_deref(),
                &req.format_id,
            )? {
                return Err(FluxError::Duplicate(format!(
                    "Already in queue/completed: '{}' ({})",
                    existing.title,
                    existing.status.as_str()
                )));
            }
        }

        let now = Utc::now().to_rfc3339();
        let job = DownloadJob {
            id: Uuid::new_v4().to_string(),
            url: url.to_string(),
            media_id: req.media_id,
            title: if req.title.trim().is_empty() {
                "Untitled Media".into()
            } else {
                req.title
            },
            media_mode: req.media_mode,
            format_id: req.format_id,
            quality_label: req.quality_label,
            format_ext: req.format_ext,
            estimated_size: req.estimated_size,
            subtitles_enabled: req.subtitles_enabled,
            subtitle_mode: req.subtitle_mode,
            subtitle_language: req.subtitle_language,
            subtitle_type: req.subtitle_type,
            save_path: save_dir.to_string_lossy().to_string(),
            output_path: None,
            file_hash: None,
            status: JobStatus::Queued,
            progress: 0.0,
            speed_bytes_per_sec: 0,
            priority: if immediate { 10 } else { 0 },
            error_message: None,
            created_at: now.clone(),
            updated_at: now,
        };

        job_store::insert_job(&self.db, &job)?;
        emit(app, names::DOWNLOAD_QUEUED, job.clone());
        self.scheduler_notify.notify_one();
        Ok(job)
    }

    async fn start_job_worker(&self, app: AppHandle, mut job: DownloadJob) {
        let (tx, mut rx) = tokio::sync::oneshot::channel::<ControlSignal>();
        self.active_signals.lock().await.insert(job.id.clone(), tx);

        let active_count = self.bandwidth.register_active();
        let rate_arg = self.bandwidth.per_job_rate_arg(active_count).await;

        let db = self.db.clone();
        let ytdlp_bin = self.ytdlp_bin.clone();
        let active_signals = self.active_signals.clone();
        let bandwidth = self.bandwidth.clone();
        let notify = self.scheduler_notify.clone();

        tokio::spawn(async move {
            job.status = JobStatus::Downloading;
            job.error_message = None;
            let _ = job_store::update_job(&db, &job);
            emit(&app, names::DOWNLOAD_STARTED, job.clone());

            let safe_title = sanitize_filename(&job.title);
            let output_template = PathBuf::from(&job.save_path)
                .join(format!("{safe_title}.%(ext)s"))
                .to_string_lossy()
                .to_string();

            let mut args: Vec<String> = vec![
                "--no-playlist".into(),
                "--newline".into(),
                "--progress".into(),
                "--color".into(),
                "never".into(),
                "--continue".into(),
                "--no-warnings".into(),
                "--progress-template".into(),
                "download:FLUX_PROG|%(progress._percent_str)s|%(progress.speed)s".into(),
                "--print".into(),
                "after_move:FLUX_FILE|%(filepath)s".into(),
                "-f".into(),
                job.format_id.clone(),
                "-o".into(),
                output_template,
            ];

            let ffmpeg_bin = locate_ffmpeg();
            if Path::new(&ffmpeg_bin).is_file() {
                args.push("--ffmpeg-location".into());
                args.push(ffmpeg_bin);
            }

            if job.media_mode == "video" && !job.format_ext.is_empty() {
                args.push("--merge-output-format".into());
                args.push(job.format_ext.clone());
            }

            if let Some(rate) = rate_arg {
                args.push("--limit-rate".into());
                args.push(rate);
            }

            args.extend(build_ytdlp_subtitle_args(
                &job.subtitle_mode,
                job.subtitles_enabled,
                &job.subtitle_language,
                &job.subtitle_type,
            ));

            args.push(job.url.clone());

            let mut cmd = Command::new(&ytdlp_bin);
            apply_no_window_tokio(&mut cmd);
            cmd.args(&args)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            let mut child = match cmd.spawn() {
                Ok(c) => c,
                Err(e) => {
                    job.status = JobStatus::Failed;
                    job.error_message = Some(format!("Failed to launch yt-dlp: {e}"));
                    let _ = job_store::update_job(&db, &job);
                    emit(&app, names::DOWNLOAD_FAILED, job.clone());
                    active_signals.lock().await.remove(&job.id);
                    bandwidth.unregister_active();
                    notify.notify_one();
                    return;
                }
            };

            let stdout = child.stdout.take();
            let stderr = child.stderr.take();
            let final_path = Arc::new(Mutex::new(None::<String>));
            let final_path_clone = final_path.clone();
            let last_stderr = Arc::new(Mutex::new(String::new()));
            let last_stderr_clone = last_stderr.clone();
            let app_prog = app.clone();
            let db_prog = db.clone();
            let mut job_prog = job.clone();

            let stderr_task = tokio::spawn(async move {
                if let Some(err) = stderr {
                    let mut lines = BufReader::new(err).lines();
                    while let Ok(Some(line)) = lines.next_line().await {
                        if !line.trim().is_empty() {
                            *last_stderr_clone.lock().await = line;
                        }
                    }
                }
            });

            let reader_task = tokio::spawn(async move {
                if let Some(out) = stdout {
                    let mut lines = BufReader::new(out).lines();
                    while let Ok(Some(line)) = lines.next_line().await {
                        if let Some(path) = line.strip_prefix("FLUX_FILE|") {
                            *final_path_clone.lock().await = Some(path.trim().to_string());
                        } else if let Some(upd) = parse_progress_line(&line) {
                            job_prog.progress = upd.percent;
                            job_prog.speed_bytes_per_sec = upd.speed_bytes_per_sec;
                            let _ = job_store::update_job(&db_prog, &job_prog);
                            emit(&app_prog, names::DOWNLOAD_PROGRESS, job_prog.clone());
                        }
                    }
                }
            });

            let outcome = tokio::select! {
                res = child.wait() => Ok(res),
                sig = &mut rx => Err(sig),
            };

            reader_task.abort();
            stderr_task.abort();
            active_signals.lock().await.remove(&job.id);
            bandwidth.unregister_active();

            match outcome {
                Err(Ok(ControlSignal::Pause)) => {
                    let _ = child.kill().await;
                    job.status = JobStatus::Paused;
                    job.speed_bytes_per_sec = 0;
                    let _ = job_store::update_job(&db, &job);
                    emit(&app, names::DOWNLOAD_PAUSED, job);
                }
                Err(Ok(ControlSignal::Cancel)) | Err(Err(_)) => {
                    let _ = child.kill().await;
                    job.status = JobStatus::Cancelled;
                    job.speed_bytes_per_sec = 0;
                    let _ = job_store::update_job(&db, &job);
                    emit(&app, names::DOWNLOAD_CANCELLED, job);
                }
                Ok(Ok(status)) if status.success() => {
                    let resolved_path = final_path.lock().await.clone();
                    if let Some(path_str) = resolved_path.filter(|p| Path::new(p).is_file()) {
                        let meta = std::fs::metadata(&path_str).ok();
                        let size = meta.map(|m| m.len()).unwrap_or(0);
                        let hash = compute_file_sha256(Path::new(&path_str)).ok();

                        job.status = JobStatus::Completed;
                        job.progress = 100.0;
                        job.speed_bytes_per_sec = 0;
                        job.output_path = Some(path_str.clone());
                        job.file_hash = hash.clone();
                        let _ = job_store::update_job(&db, &job);

                        let entry = LibraryEntry {
                            id: job.id.clone(),
                            title: job.title.clone(),
                            format: job.format_ext.to_uppercase(),
                            file_size: size,
                            file_path: path_str,
                            file_hash: hash,
                            exists: true,
                            completed_at: Utc::now().to_rfc3339(),
                        };
                        let _ = lib_store::insert_library_entry(&db, &entry);
                        emit(&app, names::DOWNLOAD_COMPLETED, job);
                    } else {
                        job.status = JobStatus::Failed;
                        job.speed_bytes_per_sec = 0;
                        job.error_message = Some("Download finished but output file was not found.".into());
                        let _ = job_store::update_job(&db, &job);
                        emit(&app, names::DOWNLOAD_FAILED, job);
                    }
                }
                Ok(Ok(status)) => {
                    let err_detail = last_stderr.lock().await.clone();
                    job.status = JobStatus::Failed;
                    job.speed_bytes_per_sec = 0;
                    job.error_message = Some(if err_detail.is_empty() {
                        format!("yt-dlp exited with status {status}")
                    } else {
                        err_detail
                    });
                    let _ = job_store::update_job(&db, &job);
                    emit(&app, names::DOWNLOAD_FAILED, job);
                }
                Ok(Err(e)) => {
                    job.status = JobStatus::Failed;
                    job.speed_bytes_per_sec = 0;
                    job.error_message = Some(format!("Process wait error: {e}"));
                    let _ = job_store::update_job(&db, &job);
                    emit(&app, names::DOWNLOAD_FAILED, job);
                }
            }

            notify.notify_one();
        });
    }

    pub async fn pause_job(&self, app: &AppHandle, job_id: &str) -> Result<DownloadJob, FluxError> {
        if let Some(tx) = self.active_signals.lock().await.remove(job_id) {
            let _ = tx.send(ControlSignal::Pause);
        }
        let mut job = job_store::get_job(&self.db, job_id)?
            .ok_or_else(|| FluxError::NotFound(format!("Job {job_id} not found")))?;
        job.status = JobStatus::Paused;
        job.speed_bytes_per_sec = 0;
        job_store::update_job(&self.db, &job)?;
        emit(app, names::DOWNLOAD_PAUSED, job.clone());
        Ok(job)
    }

    pub async fn resume_job(&self, app: &AppHandle, job_id: &str) -> Result<DownloadJob, FluxError> {
        let mut job = job_store::get_job(&self.db, job_id)?
            .ok_or_else(|| FluxError::NotFound(format!("Job {job_id} not found")))?;
        job.status = JobStatus::Queued;
        job.error_message = None;
        job_store::update_job(&self.db, &job)?;
        emit(app, names::DOWNLOAD_RESUMED, job.clone());
        self.scheduler_notify.notify_one();
        Ok(job)
    }

    pub async fn cancel_job(&self, app: &AppHandle, job_id: &str) -> Result<DownloadJob, FluxError> {
        if let Some(tx) = self.active_signals.lock().await.remove(job_id) {
            let _ = tx.send(ControlSignal::Cancel);
        }
        let mut job = job_store::get_job(&self.db, job_id)?
            .ok_or_else(|| FluxError::NotFound(format!("Job {job_id} not found")))?;
        job.status = JobStatus::Cancelled;
        job.speed_bytes_per_sec = 0;
        job_store::update_job(&self.db, &job)?;
        emit(app, names::DOWNLOAD_CANCELLED, job.clone());
        Ok(job)
    }

    pub async fn retry_job(&self, app: &AppHandle, job_id: &str) -> Result<DownloadJob, FluxError> {
        let mut job = job_store::get_job(&self.db, job_id)?
            .ok_or_else(|| FluxError::NotFound(format!("Job {job_id} not found")))?;
        job.status = JobStatus::Queued;
        job.progress = 0.0;
        job.error_message = None;
        job_store::update_job(&self.db, &job)?;
        emit(app, names::DOWNLOAD_QUEUED, job.clone());
        self.scheduler_notify.notify_one();
        Ok(job)
    }

    pub async fn remove_job(&self, app: &AppHandle, job_id: &str) -> Result<(), FluxError> {
        if let Some(tx) = self.active_signals.lock().await.remove(job_id) {
            let _ = tx.send(ControlSignal::Cancel);
        }
        job_store::delete_job(&self.db, job_id)?;
        emit(app, names::DOWNLOAD_REMOVED, serde_json::json!({ "id": job_id }));
        Ok(())
    }
}
