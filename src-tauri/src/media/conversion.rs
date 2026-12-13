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
use crate::media::ffmpeg::{
    detect_gpu_encoders, embed_thumbnail_in_media, extract_ffmpeg_error, locate_ffmpeg,
    probe_media_info, GpuEncoderInfo, MediaProbeInfo,
};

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
            .ok_or_else(|| FluxError::InvalidPath("Input file has no parent directory".into()))?
            .to_path_buf();
        let stem = input
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("converted")
            .to_string();
        let output = unique_output_path(&parent, &stem, out_ext);

        let id = Uuid::new_v4().to_string();
        let (cancel_tx, mut cancel_rx) = tokio::sync::oneshot::channel::<()>();
        self.active.lock().await.insert(id.clone(), cancel_tx);

        let active_map = self.active.clone();
        let conv_id = id.clone();
        let return_id = id.clone();

        tokio::spawn(async move {
            emit(
                &app,
                names::CONVERSION_STARTED,
                serde_json::json!({ "id": conv_id }),
            );

            let probe = probe_media_info(&input).await.unwrap_or_default();
            let gpu_info = if req.use_gpu.unwrap_or(true) {
                detect_gpu_encoders().await
            } else {
                GpuEncoderInfo::default()
            };

            let ffmpeg_bin = locate_ffmpeg();
            let gpu_encoder = gpu_info.preferred_h264.as_deref();

            let mut args = build_ffmpeg_args(&input, &output, out_ext, &req, &probe, gpu_encoder);

            let result = run_ffmpeg_with_progress(
                &ffmpeg_bin,
                &args,
                &output,
                probe.duration_secs,
                &app,
                &conv_id,
                &mut cancel_rx,
            )
            .await;

            // Automatic CPU fallback if GPU encoder failed
            let final_result = match result {
                Err(ref _err) if gpu_encoder.is_some() && !is_audio_only(out_ext) => {
                    let _ = std::fs::remove_file(&output);
                    args = build_ffmpeg_args(&input, &output, out_ext, &req, &probe, None);
                    run_ffmpeg_with_progress(
                        &ffmpeg_bin,
                        &args,
                        &output,
                        probe.duration_secs,
                        &app,
                        &conv_id,
                        &mut cancel_rx,
                    )
                    .await
                }
                other => other,
            };

            active_map.lock().await.remove(&conv_id);

            match final_result {
                Ok(true) if output.is_file() => {
                    // Embed sidecar thumbnail if present for mp4/mkv/mp3/m4a
                    if let Some(thumb) = find_sidecar_thumbnail(&parent, &stem) {
                        let _ = embed_thumbnail_in_media(&output, &thumb).await;
                    }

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
                Ok(false) => {
                    emit(
                        &app,
                        names::CONVERSION_FAILED,
                        ConversionFailedPayload {
                            id: conv_id,
                            message: "Conversion cancelled.".into(),
                        },
                    );
                }
                Ok(true) => {
                    emit(
                        &app,
                        names::CONVERSION_FAILED,
                        ConversionFailedPayload {
                            id: conv_id,
                            message: "FFmpeg finished but output file was not created.".into(),
                        },
                    );
                }
                Err(msg) => {
                    let _ = std::fs::remove_file(&output);
                    emit(
                        &app,
                        names::CONVERSION_FAILED,
                        ConversionFailedPayload {
                            id: conv_id,
                            message: msg,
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

async fn run_ffmpeg_with_progress(
    ffmpeg_bin: &str,
    args: &[String],
    output: &Path,
    duration_secs: Option<f64>,
    app: &AppHandle,
    conv_id: &str,
    cancel_rx: &mut tokio::sync::oneshot::Receiver<()>,
) -> Result<bool, String> {
    let mut cmd = Command::new(ffmpeg_bin);
    apply_no_window_tokio(&mut cmd);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to start FFmpeg: {e}"))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let app_progress = app.clone();
    let cid_progress = conv_id.to_string();
    let duration_us = duration_secs.map(|d| d * 1_000_000.0);

    let progress_task = tokio::spawn(async move {
        if let Some(out) = stdout {
            let mut lines = BufReader::new(out).lines();
            let mut last_pct = 0.0_f64;
            while let Ok(Some(line)) = lines.next_line().await {
                if let Some(val_str) = line
                    .strip_prefix("out_time_us=")
                    .or_else(|| line.strip_prefix("out_time_ms="))
                {
                    if let Ok(us) = val_str.trim().parse::<f64>() {
                        let pct = if let Some(total_us) = duration_us {
                            if total_us > 0.0 {
                                ((us / total_us) * 100.0).clamp(0.0, 99.0)
                            } else {
                                (last_pct + 2.0).min(95.0)
                            }
                        } else {
                            (last_pct + 2.0).min(95.0)
                        };
                        if pct > last_pct {
                            last_pct = pct;
                            emit(
                                &app_progress,
                                names::CONVERSION_PROGRESS,
                                ConversionProgressPayload {
                                    id: cid_progress.clone(),
                                    percent: (pct * 10.0).round() / 10.0,
                                },
                            );
                        }
                    }
                }
            }
        }
    });

    // Drain stderr concurrently so the OS pipe buffer never fills and deadlocks ffmpeg
    let stderr_task = tokio::spawn(async move {
        let mut collected = Vec::new();
        if let Some(err) = stderr {
            let mut lines = BufReader::new(err).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if collected.len() >= 100 {
                    collected.remove(0);
                }
                collected.push(line);
            }
        }
        collected
    });

    let status = tokio::select! {
        res = child.wait() => Some(res),
        _ = cancel_rx => {
            let _ = child.kill().await;
            let _ = std::fs::remove_file(output);
            None
        }
    };

    progress_task.abort();
    let stderr_lines = stderr_task.await.unwrap_or_default();

    match status {
        Some(Ok(st)) if st.success() => Ok(true),
        Some(Ok(_)) => Err(extract_ffmpeg_error(&stderr_lines)),
        Some(Err(e)) => Err(format!("FFmpeg wait error: {e}")),
        None => Ok(false),
    }
}

fn is_audio_only(ext: &str) -> bool {
    matches!(
        ext,
        "mp3" | "m4a" | "flac" | "wav" | "opus" | "ogg" | "aiff" | "wma" | "ac3"
    )
}

fn is_stream_copy_compatible(probe: &MediaProbeInfo, out_ext: &str) -> bool {
    let v = probe.video_codec.as_deref().unwrap_or("");
    let a = probe.audio_codec.as_deref().unwrap_or("");

    match out_ext {
        "mp4" | "mov" => {
            let v_ok = v.is_empty() || matches!(v, "h264" | "hevc" | "h265" | "mpeg4" | "av1");
            let a_ok = a.is_empty() || matches!(a, "aac" | "mp3" | "alac" | "ac3" | "eac3");
            v_ok && a_ok
        }
        "mkv" => true,
        "webm" => {
            let v_ok = v.is_empty() || matches!(v, "vp8" | "vp9" | "av1");
            let a_ok = a.is_empty() || matches!(a, "opus" | "vorbis");
            v_ok && a_ok
        }
        "avi" => {
            let v_ok = v.is_empty() || matches!(v, "h264" | "mpeg4" | "msmpeg4v3" | "mjpeg");
            let a_ok = a.is_empty() || matches!(a, "mp3" | "ac3" | "pcm_s16le");
            v_ok && a_ok
        }
        "m4a" => a == "aac" || a == "alac",
        "mp3" => a == "mp3",
        "opus" => a == "opus",
        "flac" => a == "flac",
        _ => false,
    }
}

fn build_ffmpeg_args(
    input: &Path,
    output: &Path,
    out_ext: &str,
    req: &ConversionRequest,
    probe: &MediaProbeInfo,
    gpu_encoder: Option<&str>,
) -> Vec<String> {
    let preset_norm = req.preset.trim().to_lowercase();
    let wants_original =
        preset_norm.is_empty() || preset_norm == "original" || preset_norm == "stream_copy";
    let will_stream_copy = wants_original && is_stream_copy_compatible(probe, out_ext);

    let mut args: Vec<String> = vec!["-y".into(), "-nostdin".into()];
    if gpu_encoder.is_some() && !will_stream_copy && !is_audio_only(out_ext) && out_ext != "gif" {
        args.extend(["-hwaccel".into(), "auto".into()]);
    }
    args.extend(["-i".into(), input.to_string_lossy().to_string()]);

    if will_stream_copy {
        if is_audio_only(out_ext) {
            args.extend(["-vn".into(), "-c:a".into(), "copy".into()]);
        } else {
            args.extend(["-c:v".into(), "copy".into(), "-c:a".into(), "copy".into()]);
        }
        if matches!(out_ext, "mp4" | "mov" | "m4a") {
            args.extend(["-movflags".into(), "+faststart".into()]);
        }
        args.extend([
            "-progress".into(),
            "pipe:1".into(),
            output.to_string_lossy().to_string(),
        ]);
        return args;
    }

    if is_audio_only(out_ext) {
        args.push("-vn".into());
        match out_ext {
            "mp3" => {
                args.extend(["-c:a".into(), "libmp3lame".into(), "-q:a".into(), "0".into()]);
            }
            "m4a" => {
                args.extend([
                    "-c:a".into(),
                    "aac".into(),
                    "-b:a".into(),
                    "256k".into(),
                    "-movflags".into(),
                    "+faststart".into(),
                ]);
            }
            "opus" => {
                args.extend(["-c:a".into(), "libopus".into(), "-b:a".into(), "192k".into()]);
            }
            _ => {}
        }
    } else {
        let quality_crf = if req.crf > 0 {
            req.crf.clamp(14, 35)
        } else {
            default_crf_for_preset(&preset_norm)
        };
        let crf_str = quality_crf.to_string();

        match out_ext {
            "webm" => {
                args.extend([
                    "-c:v".into(),
                    "libvpx-vp9".into(),
                    "-crf".into(),
                    crf_str,
                    "-b:v".into(),
                    "0".into(),
                    "-c:a".into(),
                    "libopus".into(),
                    "-b:a".into(),
                    "192k".into(),
                ]);
            }
            "gif" => {
                args.extend(["-vf".into(), "fps=15,scale=640:-1:flags=lanczos".into()]);
            }
            _ => {
                match gpu_encoder {
                    Some("h264_nvenc") => {
                        args.extend([
                            "-c:v".into(),
                            "h264_nvenc".into(),
                            "-preset".into(),
                            map_nvenc_preset(&preset_norm).into(),
                            "-rc".into(),
                            "vbr".into(),
                            "-cq".into(),
                            crf_str,
                            "-b:v".into(),
                            "0".into(),
                        ]);
                    }
                    Some("h264_amf") => {
                        args.extend([
                            "-c:v".into(),
                            "h264_amf".into(),
                            "-quality".into(),
                            "quality".into(),
                            "-rc".into(),
                            "cqp".into(),
                            "-qp_i".into(),
                            crf_str.clone(),
                            "-qp_p".into(),
                            crf_str,
                        ]);
                    }
                    Some("h264_qsv") => {
                        args.extend([
                            "-c:v".into(),
                            "h264_qsv".into(),
                            "-preset".into(),
                            "medium".into(),
                            "-global_quality".into(),
                            crf_str,
                        ]);
                    }
                    _ => {
                        args.extend([
                            "-c:v".into(),
                            "libx264".into(),
                            "-preset".into(),
                            map_preset(&preset_norm).into(),
                            "-crf".into(),
                            crf_str,
                        ]);
                    }
                }

                // Copy audio if already AAC/MP3 in MP4/MKV, otherwise encode high-bitrate AAC
                let audio_compatible = matches!(
                    probe.audio_codec.as_deref(),
                    Some("aac" | "mp3" | "ac3" | "eac3")
                );
                if audio_compatible {
                    args.extend(["-c:a".into(), "copy".into()]);
                } else {
                    args.extend(["-c:a".into(), "aac".into(), "-b:a".into(), "256k".into()]);
                }

                if matches!(out_ext, "mp4" | "mov") {
                    args.extend(["-movflags".into(), "+faststart".into()]);
                }
            }
        }
    }

    args.extend([
        "-progress".into(),
        "pipe:1".into(),
        output.to_string_lossy().to_string(),
    ]);
    args
}

fn default_crf_for_preset(preset: &str) -> u8 {
    match preset {
        "original" | "stream_copy" | "high_quality" | "" => 18,
        "balanced" => 22,
        "smaller_file" => 28,
        "fast" => 23,
        _ => 18,
    }
}

fn map_nvenc_preset(preset: &str) -> &'static str {
    match preset {
        "original" | "stream_copy" | "high_quality" | "" => "p5",
        "smaller_file" => "p6",
        "fast" => "p2",
        _ => "p4",
    }
}

fn find_sidecar_thumbnail(dir: &Path, stem: &str) -> Option<PathBuf> {
    for ext in ["jpg", "jpeg", "png", "webp"] {
        let candidate = dir.join(format!("{stem}.{ext}"));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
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
        "original" | "stream_copy" | "high_quality" | "" => "slow",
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
