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
use crate::downloader::retry::{
    backoff_seconds, classify_error, compute_file_sha256, ErrorCategory,
};
use crate::media::ffmpeg::locate_ffmpeg;
use crate::media::subtitles::build_ytdlp_subtitle_args;
use crate::network::bandwidth::BandwidthManager;
use crate::network::connectivity::{probe_connectivity, NetworkStatusPayload};
use crate::storage::database::Database;
use crate::storage::{jobs as job_store, library as lib_store, settings as settings_store};

enum ControlSignal {
    Pause,
    NetworkPause,
    Cancel,
}

#[derive(Clone, serde::Serialize)]
pub struct ProgressSnapshot {
    pub id: String,
    pub progress: f64,
    pub speed_bytes_per_sec: u64,
    pub downloaded_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub status_detail: Option<String>,
}

async fn kill_process_tree(pid: Option<u32>) {
    if let Some(pid) = pid {
        #[cfg(target_os = "windows")]
        {
            let mut cmd = Command::new("taskkill");
            apply_no_window_tokio(&mut cmd);
            cmd.args(["/PID", &pid.to_string(), "/T", "/F"])
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            let _ = cmd.status().await;
        }
    }
}

#[derive(Clone)]
pub struct DownloadManager {
    db: Database,
    bandwidth: BandwidthManager,
    ytdlp_bin: String,
    active_signals: Arc<Mutex<HashMap<String, tokio::sync::oneshot::Sender<ControlSignal>>>>,
    scheduler_notify: Arc<Notify>,
    max_parallel: Arc<Mutex<usize>>,
    progress_buffer: Arc<Mutex<HashMap<String, ProgressSnapshot>>>,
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
            progress_buffer: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub async fn set_max_parallel(&self, count: u8) {
        *self.max_parallel.lock().await = count.max(1) as usize;
        self.scheduler_notify.notify_one();
    }

    pub fn ytdlp_bin(&self) -> &str {
        &self.ytdlp_bin
    }

    pub fn spawn_scheduler(&self, app: AppHandle) {
        let mgr = self.clone();
        let app_sched = app.clone();
        tauri::async_runtime::spawn(async move {
            loop {
                mgr.schedule_next(&app_sched).await;
                mgr.scheduler_notify.notified().await;
            }
        });

        let buffer = self.progress_buffer.clone();
        let app_emitter = app.clone();
        tauri::async_runtime::spawn(async move {
            let mut ticker = tokio::time::interval(std::time::Duration::from_millis(150));
            loop {
                ticker.tick().await;
                let batch: Vec<ProgressSnapshot> = {
                    let mut guard = buffer.lock().await;
                    if guard.is_empty() {
                        continue;
                    }
                    guard.drain().map(|(_, v)| v).collect()
                };
                emit(&app_emitter, names::DOWNLOAD_PROGRESS_BATCH, batch);
            }
        });

        let mgr_net = self.clone();
        let app_net = app;
        tauri::async_runtime::spawn(async move {
            let mut was_online = true;
            let mut consecutive_ok: u8 = 2;
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(4)).await;
                let ok = probe_connectivity().await;
                if ok {
                    consecutive_ok = consecutive_ok.saturating_add(1);
                    if !was_online && consecutive_ok >= 2 {
                        was_online = true;
                        let resumed = mgr_net.auto_resume_waiting_jobs(&app_net).await;
                        emit(
                            &app_net,
                            names::NETWORK_STATUS,
                            NetworkStatusPayload {
                                online: true,
                                waiting_count: 0,
                            },
                        );
                        if resumed > 0 {
                            mgr_net.scheduler_notify.notify_one();
                        }
                    }
                } else {
                    consecutive_ok = 0;
                    if was_online {
                        was_online = false;
                        let waiting_count = mgr_net.pause_active_for_network(&app_net).await;
                        emit(
                            &app_net,
                            names::NETWORK_STATUS,
                            NetworkStatusPayload {
                                online: false,
                                waiting_count,
                            },
                        );
                    }
                }
            }
        });
    }

    async fn pause_active_for_network(&self, _app: &AppHandle) -> usize {
        let mut guard = self.active_signals.lock().await;
        let count = guard.len();
        for (_, tx) in guard.drain() {
            let _ = tx.send(ControlSignal::NetworkPause);
        }
        count
    }

    async fn auto_resume_waiting_jobs(&self, app: &AppHandle) -> usize {
        let Ok(jobs) = job_store::list_jobs(&self.db) else {
            return 0;
        };
        let mut resumed = 0;
        for mut job in jobs {
            if job.status == JobStatus::WaitingForNetwork {
                job.status = JobStatus::Queued;
                job.attempt = 0;
                job.retry_in_secs = None;
                job.error_message = None;
                job.status_detail = Some("Network restored, resuming...".into());
                if job_store::update_job(&self.db, &job).is_ok() {
                    emit(app, names::DOWNLOAD_RESUMED, job);
                    resumed += 1;
                    tokio::time::sleep(std::time::Duration::from_millis(350)).await;
                }
            }
        }
        resumed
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
        let mut save_dir = validate_save_directory(&req.save_path)?;
        if let Some(ref pl_title) = req.playlist_title {
            let trimmed = pl_title.trim();
            if !trimmed.is_empty() {
                let sub = save_dir.join(sanitize_filename(trimmed));
                save_dir = validate_save_directory(&sub.to_string_lossy())?;
            }
        }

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
            playlist_id: req.playlist_id,
            playlist_title: req.playlist_title,
            thumbnail_url: req.thumbnail_url,
            status_detail: None,
            attempt: 0,
            max_attempts: 6,
            retry_in_secs: None,
            audio_format_id: req.audio_format_id,
            audio_label: req.audio_label,
            ceiling_height: req.ceiling_height,
            container: req.container,
        };

        job_store::insert_job(&self.db, &job)?;
        emit(app, names::DOWNLOAD_QUEUED, job.clone());
        if immediate {
            self.scheduler_notify.notify_one();
        }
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
        let progress_buffer = self.progress_buffer.clone();

        tokio::spawn(async move {
            job.status = JobStatus::Downloading;
            job.error_message = None;
            job.retry_in_secs = None;
            let _ = job_store::update_job(&db, &job);
            emit(&app, names::DOWNLOAD_STARTED, job.clone());

            let job_id_cleanup = job.id.clone();
            let safe_title = sanitize_filename(&job.title);
            let output_template = PathBuf::from(&job.save_path)
                .join(format!("{safe_title}.%(ext)s"))
                .to_string_lossy()
                .to_string();

            let mut attempt: u32 = job.attempt;
            let max_attempts: u32 = job.max_attempts.max(6);
            let mut last_bytes: u64 = 0;
            let mut force_no_continue = false;
            let mut disable_subtitles = false;

            loop {
                job.status = JobStatus::Downloading;
                job.retry_in_secs = None;
                let _ = job_store::update_job(&db, &job);

                let format_selector = if let Some(h) = job.ceiling_height {
                    let is_mp4 = job
                        .container
                        .as_deref()
                        .map(|c| c.eq_ignore_ascii_case("mp4"))
                        .unwrap_or(false);
                    if is_mp4 {
                        format!(
                            "bestvideo[height<={h}][ext=mp4]+bestaudio[ext=m4a]/bestvideo[height<={h}]+bestaudio/best[height<={h}]/best"
                        )
                    } else {
                        format!("bestvideo[height<={h}]+bestaudio/best[height<={h}]/best")
                    }
                } else {
                    job.format_id.clone()
                };

                let mut args: Vec<String> = vec![
                    "--no-playlist".into(),
                    "--newline".into(),
                    "--progress".into(),
                    "--color".into(),
                    "never".into(),
                    "--retries".into(),
                    "2".into(),
                    "--fragment-retries".into(),
                    "2".into(),
                    "--socket-timeout".into(),
                    "15".into(),
                    "--no-warnings".into(),
                    "--progress-template".into(),
                    "download:FLUX_PROG|%(progress._percent_str)s|%(progress.speed)s|%(progress.downloaded_bytes)s|%(progress.total_bytes)s".into(),
                    "--print".into(),
                    "after_move:FLUX_FILE|%(filepath)s".into(),
                    "-f".into(),
                    format_selector,
                    "-o".into(),
                    output_template.clone(),
                ];

                if !force_no_continue {
                    args.push("--continue".into());
                } else {
                    args.push("--no-continue".into());
                    force_no_continue = false;
                }

                let ffmpeg_bin = locate_ffmpeg();
                if Path::new(&ffmpeg_bin).is_file() {
                    args.push("--ffmpeg-location".into());
                    args.push(ffmpeg_bin);
                }

                if job.media_mode == "video" && !job.format_ext.is_empty() {
                    args.push("--merge-output-format".into());
                    args.push(job.format_ext.clone());
                }

                if let Some(ref rate) = rate_arg {
                    args.push("--limit-rate".into());
                    args.push(rate.clone());
                }

                if !disable_subtitles {
                    args.extend(build_ytdlp_subtitle_args(
                        &job.subtitle_mode,
                        job.subtitles_enabled,
                        &job.subtitle_language,
                        &job.subtitle_type,
                    ));
                }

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
                        break;
                    }
                };

                let child_pid = child.id();
                let stdout = child.stdout.take();
                let stderr = child.stderr.take();
                let final_path = Arc::new(Mutex::new(None::<String>));
                let final_path_clone = final_path.clone();
                let last_stderr = Arc::new(Mutex::new(String::new()));
                let last_stderr_clone = last_stderr.clone();
                let last_progress_at = Arc::new(Mutex::new(tokio::time::Instant::now()));
                let last_progress_reader = last_progress_at.clone();
                let current_bytes = Arc::new(Mutex::new(last_bytes));
                let current_bytes_reader = current_bytes.clone();

                let status_detail_shared = Arc::new(Mutex::new(None::<String>));
                let status_detail_stderr = status_detail_shared.clone();
                let stderr_task = tokio::spawn(async move {
                    if let Some(err) = stderr {
                        let mut lines = BufReader::new(err).lines();
                        while let Ok(Some(line)) = lines.next_line().await {
                            if !line.trim().is_empty() {
                                if line.contains("There are no subtitles") {
                                    *status_detail_stderr.lock().await = Some("Subtitle missing".to_string());
                                }
                                *last_stderr_clone.lock().await = line;
                            }
                        }
                    }
                });

                let progress_buffer_clone = progress_buffer.clone();
                let job_id_prog = job.id.clone();
                let job_estimated_size = job.estimated_size.unwrap_or(0);
                let status_detail_stdout = status_detail_shared.clone();
                let reader_task = tokio::spawn(async move {
                    if let Some(out) = stdout {
                        let mut lines = BufReader::new(out).lines();
                        let mut phase: u8 = 0;
                        let mut last_pct: f64 = 0.0;
                        let mut completed_streams_bytes: u64 = 0;
                        let mut current_stream_downloaded: u64 = 0;
                        let mut current_stream_total: u64 = 0;
                        while let Ok(Some(line)) = lines.next_line().await {
                            if let Some(path) = line.strip_prefix("FLUX_FILE|") {
                                *final_path_clone.lock().await = Some(path.trim().to_string());
                                *last_progress_reader.lock().await = tokio::time::Instant::now();
                            } else if line.contains("[download] Destination:") {
                                *last_progress_reader.lock().await = tokio::time::Instant::now();
                                completed_streams_bytes += current_stream_total.max(current_stream_downloaded);
                                current_stream_downloaded = 0;
                                current_stream_total = 0;
                                let lower = line.to_lowercase();
                                let detail = if lower.ends_with(".vtt") || lower.ends_with(".srt") || lower.ends_with(".ass") {
                                    "Downloading subtitle"
                                } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") || lower.ends_with(".webp") || lower.ends_with(".png") {
                                    "Downloading thumbnail"
                                } else if lower.ends_with(".m4a") || lower.ends_with(".webm") || lower.ends_with(".opus") || phase == 1 {
                                    phase = 1;
                                    "Downloading audio"
                                } else {
                                    "Downloading video"
                                };
                                *status_detail_stdout.lock().await = Some(detail.to_string());
                            } else if line.contains("There are no subtitles") {
                                *status_detail_stdout.lock().await = Some("Subtitle missing".to_string());
                            } else if line.contains("[Merger]")
                                || line.contains("[ffmpeg]")
                                || line.contains("Merging formats")
                            {
                                *last_progress_reader.lock().await = tokio::time::Instant::now();
                                phase = 2;
                                last_pct = last_pct.max(95.0);
                                *status_detail_stdout.lock().await = Some("Merging".to_string());
                                let detail = status_detail_stdout.lock().await.clone();
                                let mut guard = progress_buffer_clone.lock().await;
                                guard.insert(
                                    job_id_prog.clone(),
                                    ProgressSnapshot {
                                        id: job_id_prog.clone(),
                                        progress: last_pct,
                                        speed_bytes_per_sec: 0,
                                        downloaded_bytes: None,
                                        total_bytes: None,
                                        status_detail: detail,
                                    },
                                );
                            } else if let Some(upd) = parse_progress_line(&line) {
                                if let Some(b) = upd.downloaded_bytes {
                                    current_stream_downloaded = b;
                                }
                                if let Some(t) = upd.total_bytes {
                                    current_stream_total = t;
                                }
                                let overall_downloaded = completed_streams_bytes + current_stream_downloaded;
                                let overall_total = if job_estimated_size > 0 {
                                    job_estimated_size.max(overall_downloaded)
                                } else {
                                    completed_streams_bytes + current_stream_total.max(current_stream_downloaded)
                                };

                                {
                                    let mut cb = current_bytes_reader.lock().await;
                                    if overall_downloaded > *cb {
                                        *cb = overall_downloaded;
                                        *last_progress_reader.lock().await = tokio::time::Instant::now();
                                    } else if upd.downloaded_bytes.is_none() {
                                        *last_progress_reader.lock().await = tokio::time::Instant::now();
                                    }
                                }

                                let mapped = if overall_total > 0 {
                                    (overall_downloaded as f64 / overall_total as f64) * 95.0
                                } else {
                                    upd.percent * 0.95
                                };
                                last_pct = mapped.clamp(0.0, 95.0).max(last_pct);
                                let detail = status_detail_stdout.lock().await.clone();
                                let mut guard = progress_buffer_clone.lock().await;
                                guard.insert(
                                    job_id_prog.clone(),
                                    ProgressSnapshot {
                                        id: job_id_prog.clone(),
                                        progress: last_pct,
                                        speed_bytes_per_sec: upd.speed_bytes_per_sec,
                                        downloaded_bytes: Some(overall_downloaded),
                                        total_bytes: if overall_total > 0 { Some(overall_total) } else { None },
                                        status_detail: detail,
                                    },
                                );
                            }
                        }
                    }
                });

                let stall_watchdog = async {
                    loop {
                        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                        if last_progress_at.lock().await.elapsed() >= std::time::Duration::from_secs(30) {
                            break;
                        }
                    }
                };

                enum AttemptOutcome {
                    Exited(std::io::Result<std::process::ExitStatus>),
                    Signal(Result<ControlSignal, tokio::sync::oneshot::error::RecvError>),
                    Stalled,
                }

                let outcome = tokio::select! {
                    res = child.wait() => AttemptOutcome::Exited(res),
                    sig = &mut rx => AttemptOutcome::Signal(sig),
                    _ = stall_watchdog => AttemptOutcome::Stalled,
                };

                reader_task.abort();
                stderr_task.abort();

                match outcome {
                    AttemptOutcome::Signal(Ok(ControlSignal::Pause)) => {
                        kill_process_tree(child_pid).await;
                        let _ = child.kill().await;
                        let _ = child.wait().await;
                        job.status = JobStatus::Paused;
                        job.speed_bytes_per_sec = 0;
                        job.retry_in_secs = None;
                        let _ = job_store::update_job(&db, &job);
                        emit(&app, names::DOWNLOAD_PAUSED, job);
                        break;
                    }
                    AttemptOutcome::Signal(Ok(ControlSignal::NetworkPause)) => {
                        kill_process_tree(child_pid).await;
                        let _ = child.kill().await;
                        let _ = child.wait().await;
                        job.status = JobStatus::WaitingForNetwork;
                        job.speed_bytes_per_sec = 0;
                        job.retry_in_secs = None;
                        job.status_detail = Some("Waiting for network".into());
                        let _ = job_store::update_job(&db, &job);
                        emit(&app, names::DOWNLOAD_PAUSED, job);
                        break;
                    }
                    AttemptOutcome::Signal(Ok(ControlSignal::Cancel)) | AttemptOutcome::Signal(Err(_)) => {
                        kill_process_tree(child_pid).await;
                        let _ = child.kill().await;
                        let _ = child.wait().await;
                        cleanup_partial_files(&job.save_path, &job.title);
                        job.status = JobStatus::Cancelled;
                        job.speed_bytes_per_sec = 0;
                        job.retry_in_secs = None;
                        let _ = job_store::update_job(&db, &job);
                        emit(&app, names::DOWNLOAD_CANCELLED, job);
                        break;
                    }
                    AttemptOutcome::Exited(Ok(status)) if status.success() => {
                        let resolved_path = final_path.lock().await.clone();
                        if let Some(path_str) = resolved_path.filter(|p| Path::new(p).is_file()) {
                            let meta = std::fs::metadata(&path_str).ok();
                            let size = meta.map(|m| m.len()).unwrap_or(0);
                            let hash = compute_file_sha256(Path::new(&path_str)).ok();

                            job.status = JobStatus::Completed;
                            job.progress = 100.0;
                            job.speed_bytes_per_sec = 0;
                            job.attempt = 0;
                            job.retry_in_secs = None;
                            job.error_message = None;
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
                                thumbnail_url: job.thumbnail_url.clone(),
                                url: Some(job.url.clone()),
                                format_id: Some(job.format_id.clone()),
                                quality_label: Some(job.quality_label.clone()),
                                format_ext: Some(job.format_ext.clone()),
                                save_path: Some(job.save_path.clone()),
                            };
                            let limit = settings_store::load_settings(&db)
                                .map(|s| s.library_history_limit)
                                .unwrap_or(100);
                            let _ = lib_store::insert_library_entry(&db, &entry, limit);
                            emit(&app, names::DOWNLOAD_COMPLETED, job);
                        } else {
                            cleanup_partial_files(&job.save_path, &job.title);
                            job.status = JobStatus::Failed;
                            job.speed_bytes_per_sec = 0;
                            job.error_message = Some("Download finished but output file was not found.".into());
                            let _ = job_store::update_job(&db, &job);
                            emit(&app, names::DOWNLOAD_FAILED, job);
                        }
                        break;
                    }
                    AttemptOutcome::Stalled | AttemptOutcome::Exited(_) => {
                        let stalled = matches!(outcome, AttemptOutcome::Stalled);
                        if stalled {
                            kill_process_tree(child_pid).await;
                            let _ = child.kill().await;
                            let _ = child.wait().await;
                        }

                        let new_bytes = *current_bytes.lock().await;
                        if new_bytes > last_bytes {
                            last_bytes = new_bytes;
                            attempt = 0;
                        }
                        attempt += 1;

                        let err_msg = if stalled {
                            "Download stalled: no bytes received for 30s".to_string()
                        } else {
                            let err_detail = last_stderr.lock().await.clone();
                            if err_detail.is_empty() {
                                "yt-dlp exited unexpectedly".to_string()
                            } else {
                                err_detail
                            }
                        };

                        let lower_err = err_msg.to_lowercase();
                        let is_subtitle_err = !disable_subtitles
                            && (job.subtitles_enabled || job.subtitle_mode != "off")
                            && (lower_err.contains("subtitle")
                                || lower_err.contains("write-subs")
                                || lower_err.contains("write-auto-subs")
                                || lower_err.contains(".vtt")
                                || lower_err.contains(".srt")
                                || lower_err.contains(".ass"));
                        if is_subtitle_err {
                            disable_subtitles = true;
                            job.status_detail = Some("Subtitle unavailable, downloading without subtitles".into());
                            let _ = job_store::update_job(&db, &job);
                            continue;
                        }

                        let category = if stalled {
                            ErrorCategory::NetworkOrTimeout
                        } else {
                            classify_error(&err_msg)
                        };

                        if category == ErrorCategory::Permanent {
                            job.status = JobStatus::Failed;
                            job.speed_bytes_per_sec = 0;
                            job.error_message = Some(err_msg);
                            let _ = job_store::update_job(&db, &job);
                            emit(&app, names::DOWNLOAD_FAILED, job);
                            break;
                        }

                        if attempt >= max_attempts {
                            job.status = JobStatus::NeedsAttention;
                            job.speed_bytes_per_sec = 0;
                            job.attempt = attempt;
                            job.max_attempts = max_attempts;
                            job.retry_in_secs = None;
                            job.error_message = Some(format!(
                                "Stopped after {max_attempts} consecutive failures without progress: {err_msg}"
                            ));
                            job.status_detail = Some("Needs attention".into());
                            let _ = job_store::update_job(&db, &job);
                            emit(&app, names::DOWNLOAD_FAILED, job);
                            break;
                        }

                        match category {
                            ErrorCategory::CorruptPart => {
                                cleanup_partial_files(&job.save_path, &job.title);
                                force_no_continue = true;
                                last_bytes = 0;
                            }
                            ErrorCategory::NetworkOrTimeout => {
                                if !probe_connectivity().await {
                                    job.status = JobStatus::WaitingForNetwork;
                                    job.speed_bytes_per_sec = 0;
                                    job.retry_in_secs = None;
                                    job.status_detail = Some("Waiting for network".into());
                                    let _ = job_store::update_job(&db, &job);
                                    emit(&app, names::DOWNLOAD_PAUSED, job);
                                    break;
                                }
                            }
                            _ => {}
                        }

                        let delay = backoff_seconds(attempt, &category);
                        job.status = JobStatus::Retrying;
                        job.speed_bytes_per_sec = 0;
                        job.attempt = attempt;
                        job.max_attempts = max_attempts;
                        job.retry_in_secs = Some(delay);
                        job.error_message = Some(err_msg);
                        job.status_detail = Some(format!("Retrying in {delay}s (attempt {attempt} of {max_attempts})"));
                        let _ = job_store::update_job(&db, &job);
                        emit(&app, names::DOWNLOAD_PROGRESS, job.clone());

                        tokio::select! {
                            _ = tokio::time::sleep(std::time::Duration::from_secs(delay)) => {},
                            sig = &mut rx => {
                                match sig {
                                    Ok(ControlSignal::Pause) => {
                                        job.status = JobStatus::Paused;
                                        job.retry_in_secs = None;
                                        let _ = job_store::update_job(&db, &job);
                                        emit(&app, names::DOWNLOAD_PAUSED, job);
                                    }
                                    Ok(ControlSignal::NetworkPause) => {
                                        job.status = JobStatus::WaitingForNetwork;
                                        job.retry_in_secs = None;
                                        let _ = job_store::update_job(&db, &job);
                                        emit(&app, names::DOWNLOAD_PAUSED, job);
                                    }
                                    _ => {
                                        cleanup_partial_files(&job.save_path, &job.title);
                                        job.status = JobStatus::Cancelled;
                                        job.retry_in_secs = None;
                                        let _ = job_store::update_job(&db, &job);
                                        emit(&app, names::DOWNLOAD_CANCELLED, job);
                                    }
                                }
                                break;
                            }
                        }
                    }
                }
            }

            active_signals.lock().await.remove(&job_id_cleanup);
            bandwidth.unregister_active();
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
        cleanup_partial_files(&job.save_path, &job.title);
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
        if let Ok(Some(job)) = job_store::get_job(&self.db, job_id) {
            cleanup_partial_files(&job.save_path, &job.title);
        }
        job_store::delete_job(&self.db, job_id)?;
        emit(app, names::DOWNLOAD_REMOVED, serde_json::json!({ "id": job_id }));
        Ok(())
    }

    pub async fn start_all(&self, app: &AppHandle) -> Result<usize, FluxError> {
        let jobs = job_store::list_jobs(&self.db)?;
        let mut started = 0;
        for mut job in jobs {
            if matches!(
                job.status,
                JobStatus::Queued | JobStatus::Paused | JobStatus::WaitingForNetwork | JobStatus::NeedsAttention
            ) {
                job.status = JobStatus::Queued;
                job.attempt = 0;
                job.retry_in_secs = None;
                job.error_message = None;
                job_store::update_job(&self.db, &job)?;
                emit(app, names::DOWNLOAD_RESUMED, job);
                started += 1;
            }
        }
        if started > 0 {
            self.scheduler_notify.notify_one();
        }
        Ok(started)
    }

    pub async fn pause_all(&self, app: &AppHandle) -> Result<usize, FluxError> {
        let mut paused = 0;
        let active_ids: Vec<String> = {
            let mut guard = self.active_signals.lock().await;
            let ids: Vec<String> = guard.keys().cloned().collect();
            for (_, tx) in guard.drain() {
                let _ = tx.send(ControlSignal::Pause);
            }
            ids
        };

        let jobs = job_store::list_jobs(&self.db)?;
        for mut job in jobs {
            if active_ids.contains(&job.id)
                || matches!(
                    job.status,
                    JobStatus::Queued | JobStatus::Downloading | JobStatus::Extracting | JobStatus::Retrying
                )
            {
                job.status = JobStatus::Paused;
                job.speed_bytes_per_sec = 0;
                job.retry_in_secs = None;
                job_store::update_job(&self.db, &job)?;
                emit(app, names::DOWNLOAD_PAUSED, job);
                paused += 1;
            }
        }
        Ok(paused)
    }
}

pub fn cleanup_partial_files(save_path: &str, title: &str) {
    let prefix = sanitize_filename(title);
    if prefix.is_empty() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(save_path) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str.starts_with(&prefix)
            && (name_str.ends_with(".part")
                || name_str.ends_with(".ytdl")
                || name_str.ends_with(".temp")
                || name_str.contains(".part-Frag"))
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}
