use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use serde::Serialize;
use tauri::AppHandle;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::core::errors::FluxError;
use crate::core::events::{emit, names};
use crate::core::models::ConversionRequest;
use crate::core::validation::{apply_no_window_tokio, validate_existing_file};
use crate::media::ffmpeg::locate_ffmpeg;

#[derive(Clone)]
pub struct ConversionManager {
    active: Arc<Mutex<HashMap<String, tokio::sync::oneshot::Sender<()>>>>,
}

#[derive(Clone, Serialize)]
struct ConversionProgressPayload {
    id: String,
    percent: f64,
}

#[derive(Clone, Serialize)]
struct ConversionCompletedPayload {
    id: String,
    output_path: String,
}

#[derive(Clone, Serialize)]
struct ConversionFailedPayload {
    id: String,
    message: String,
}

impl ConversionManager {
    pub fn new() -> Self {
        Self {
            active: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub async fn start_conversion(
        &self,
        app: AppHandle,
        req: ConversionRequest,
    ) -> Result<String, FluxError> {
        let input = validate_existing_file(&req.input_path)?;
        let out_ext = normalize_ext(&req.output_format)?;

        let parent = input
            .parent()
            .ok_or_else(|| FluxError::InvalidPath("Input file has no parent directory".into()))?;
        let stem = input
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("converted");
        let output = unique_output_path(parent, stem, out_ext);

        let id = Uuid::new_v4().to_string();
        let (cancel_tx, mut cancel_rx) = tokio::sync::oneshot::channel::<()>();
        self.active.lock().await.insert(id.clone(), cancel_tx);

        let active_map = self.active.clone();
        let conv_id = id.clone();
        let return_id = id.clone();

        tokio::spawn(async move {
            emit(&app, names::CONVERSION_STARTED, serde_json::json!({ "id": conv_id }));

            let ffmpeg_bin = locate_ffmpeg();
            let mut args: Vec<String> = vec![
                "-y".into(),
                "-i".into(),
                input.to_string_lossy().to_string(),
            ];

            let is_audio_only = matches!(
                out_ext,
                "mp3" | "m4a" | "flac" | "wav" | "opus" | "ogg" | "aiff" | "wma" | "ac3"
            );

            if is_audio_only {
                args.push("-vn".into());
                match out_ext {
                    "mp3" => {
                        args.extend(["-c:a".into(), "libmp3lame".into(), "-q:a".into(), "2".into()]);
                    }
                    "m4a" => {
                        args.extend(["-c:a".into(), "aac".into(), "-b:a".into(), "192k".into()]);
                    }
                    "opus" => {
                        args.extend(["-c:a".into(), "libopus".into(), "-b:a".into(), "160k".into()]);
                    }
                    _ => {}
                }
            } else {
                let ffmpeg_preset = map_preset(&req.preset);
                let crf = req.crf.clamp(14, 35).to_string();
                match out_ext {
                    "webm" => {
                        args.extend([
                            "-c:v".into(),
                            "libvpx-vp9".into(),
                            "-crf".into(),
                            crf,
                            "-b:v".into(),
                            "0".into(),
                            "-c:a".into(),
                            "libopus".into(),
                        ]);
                    }
                    "gif" => {
                        args.extend(["-vf".into(), "fps=15,scale=640:-1:flags=lanczos".into()]);
                    }
                    _ => {
                        args.extend([
                            "-c:v".into(),
                            "libx264".into(),
                            "-preset".into(),
                            ffmpeg_preset.into(),
                            "-crf".into(),
                            crf,
                            "-c:a".into(),
                            "aac".into(),
                            "-b:a".into(),
                            "192k".into(),
                        ]);
                    }
                }
            }

            args.extend([
                "-progress".into(),
                "pipe:1".into(),
                output.to_string_lossy().to_string(),
            ]);

            let mut cmd = Command::new(&ffmpeg_bin);
            apply_no_window_tokio(&mut cmd);
            cmd.args(&args)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            let mut child = match cmd.spawn() {
                Ok(c) => c,
                Err(e) => {
                    active_map.lock().await.remove(&conv_id);
                    emit(
                        &app,
                        names::CONVERSION_FAILED,
                        ConversionFailedPayload {
                            id: conv_id,
                            message: format!("Failed to start FFmpeg: {e}"),
                        },
                    );
                    return;
                }
            };

            let stdout = child.stdout.take();
            let app_progress = app.clone();
            let cid_progress = conv_id.clone();
            let progress_task = tokio::spawn(async move {
                if let Some(out) = stdout {
                    let mut lines = BufReader::new(out).lines();
                    let mut last_pct = 0.0_f64;
                    while let Ok(Some(line)) = lines.next_line().await {
                        if line.starts_with("out_time_ms=") {
                            last_pct = (last_pct + 5.0).min(95.0);
                            emit(
                                &app_progress,
                                names::CONVERSION_PROGRESS,
                                ConversionProgressPayload {
                                    id: cid_progress.clone(),
                                    percent: last_pct,
                                },
                            );
                        }
                    }
                }
            });

            let status = tokio::select! {
                res = child.wait() => Some(res),
                _ = &mut cancel_rx => {
                    let _ = child.kill().await;
                    let _ = std::fs::remove_file(&output);
                    None
                }
            };

            progress_task.abort();
            active_map.lock().await.remove(&conv_id);

            match status {
                Some(Ok(st)) if st.success() && output.is_file() => {
                    if !req.keep_original {
                        let _ = std::fs::remove_file(&input);
                    }
                    emit(
                        &app,
                        names::CONVERSION_COMPLETED,
                        ConversionCompletedPayload {
                            id: conv_id,
                            output_path: output.to_string_lossy().to_string(),
                        },
                    );
                }
                Some(Ok(_)) => {
                    emit(
                        &app,
                        names::CONVERSION_FAILED,
                        ConversionFailedPayload {
                            id: conv_id,
                            message: "FFmpeg conversion failed.".into(),
                        },
                    );
                }
                Some(Err(e)) => {
                    emit(
                        &app,
                        names::CONVERSION_FAILED,
                        ConversionFailedPayload {
                            id: conv_id,
                            message: format!("FFmpeg wait error: {e}"),
                        },
                    );
                }
                None => {
                    emit(
                        &app,
                        names::CONVERSION_FAILED,
                        ConversionFailedPayload {
                            id: conv_id,
                            message: "Conversion cancelled.".into(),
                        },
                    );
                }
            }
        });

        Ok(return_id)
    }

    pub async fn cancel_conversion(&self, id: &str) -> Result<(), FluxError> {
        if let Some(tx) = self.active.lock().await.remove(id) {
            let _ = tx.send(());
            Ok(())
        } else {
            Err(FluxError::NotFound("Active conversion not found".into()))
        }
    }
}

pub fn normalize_ext(raw: &str) -> Result<&'static str, FluxError> {
    match raw.trim().to_lowercase().as_str() {
        "mp4" => Ok("mp4"),
        "mkv" => Ok("mkv"),
        "webm" => Ok("webm"),
        "mov" => Ok("mov"),
        "avi" => Ok("avi"),
        "gif" => Ok("gif"),
        "mp3" => Ok("mp3"),
        "m4a" => Ok("m4a"),
        "flac" => Ok("flac"),
        "wav" => Ok("wav"),
        "opus" => Ok("opus"),
        "ogg" => Ok("ogg"),
        other => Err(FluxError::Validation(format!(
            "Unsupported conversion format: {other}"
        ))),
    }
}

pub fn map_preset(preset: &str) -> &'static str {
    match preset {
        "high_quality" => "slow",
        "smaller_file" => "veryslow",
        "fast" => "veryfast",
        _ => "medium",
    }
}

fn unique_output_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let mut candidate = dir.join(format!("{stem}_converted.{ext}"));
    let mut idx = 1;
    while candidate.exists() {
        candidate = dir.join(format!("{stem}_converted_{idx}.{ext}"));
        idx += 1;
    }
    candidate
}
