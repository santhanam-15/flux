use std::path::{Path, PathBuf};
use std::process::Stdio;
use serde::Serialize;
use tokio::process::Command;
use tokio::sync::OnceCell;

use crate::core::errors::FluxError;
use crate::core::models::EngineInfo;
use crate::core::validation::apply_no_window_tokio;

#[derive(Debug, Clone, Serialize, Default)]
pub struct GpuEncoderInfo {
    pub has_nvenc: bool,
    pub has_hevc_nvenc: bool,
    pub has_amf: bool,
    pub has_hevc_amf: bool,
    pub has_qsv: bool,
    pub has_hevc_qsv: bool,
    pub preferred_h264: Option<String>,
    pub preferred_hevc: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct MediaProbeInfo {
    pub duration_secs: Option<f64>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
}

static GPU_CACHE: OnceCell<GpuEncoderInfo> = OnceCell::const_new();

pub fn locate_ffmpeg() -> String {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let local = dir.join("ffmpeg.exe");
            if local.is_file() {
                return local.to_string_lossy().to_string();
            }
        }
    }

    let fallback_candidates = [
        r"D:\I FILES\projects\yd\ffmpeg.exe",
        r"C:\ffmpeg\bin\ffmpeg.exe",
    ];
    for candidate in fallback_candidates {
        if PathBuf::from(candidate).is_file() {
            return candidate.to_string();
        }
    }

    "ffmpeg".to_string()
}

pub fn locate_ffprobe() -> Option<String> {
    let ffmpeg = locate_ffmpeg();
    if let Some(parent) = PathBuf::from(&ffmpeg).parent() {
        let probe = parent.join("ffprobe.exe");
        if probe.is_file() {
            return Some(probe.to_string_lossy().to_string());
        }
    }
    Some("ffprobe".to_string())
}

pub async fn check_ffmpeg_health() -> EngineInfo {
    let bin = locate_ffmpeg();
    let mut cmd = Command::new(&bin);
    apply_no_window_tokio(&mut cmd);
    cmd.arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    match cmd.output().await {
        Ok(out) if out.status.success() => {
            let first_line = String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .unwrap_or("ffmpeg")
                .to_string();
            let version = first_line
                .split_whitespace()
                .nth(2)
                .map(String::from)
                .or(Some(first_line));
            EngineInfo {
                available: true,
                version,
                message: "Connected".into(),
            }
        }
        Ok(out) => EngineInfo {
            available: false,
            version: None,
            message: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        },
        Err(e) => EngineInfo {
            available: false,
            version: None,
            message: format!("Not found ({e})"),
        },
    }
}

pub async fn detect_gpu_encoders() -> GpuEncoderInfo {
    GPU_CACHE
        .get_or_init(|| async {
            let bin = locate_ffmpeg();
            let mut cmd = Command::new(&bin);
            apply_no_window_tokio(&mut cmd);
            cmd.args(["-hide_banner", "-encoders"])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            let Ok(out) = cmd.output().await else {
                return GpuEncoderInfo::default();
            };
            if !out.status.success() {
                return GpuEncoderInfo::default();
            }

            let text = String::from_utf8_lossy(&out.stdout);
            let has_nvenc = text.contains("h264_nvenc");
            let has_hevc_nvenc = text.contains("hevc_nvenc");
            let has_amf = text.contains("h264_amf");
            let has_hevc_amf = text.contains("hevc_amf");
            let has_qsv = text.contains("h264_qsv");
            let has_hevc_qsv = text.contains("hevc_qsv");

            let preferred_h264 = if has_nvenc {
                Some("h264_nvenc".to_string())
            } else if has_amf {
                Some("h264_amf".to_string())
            } else if has_qsv {
                Some("h264_qsv".to_string())
            } else {
                None
            };

            let preferred_hevc = if has_hevc_nvenc {
                Some("hevc_nvenc".to_string())
            } else if has_hevc_amf {
                Some("hevc_amf".to_string())
            } else if has_hevc_qsv {
                Some("hevc_qsv".to_string())
            } else {
                None
            };

            GpuEncoderInfo {
                has_nvenc,
                has_hevc_nvenc,
                has_amf,
                has_hevc_amf,
                has_qsv,
                has_hevc_qsv,
                preferred_h264,
                preferred_hevc,
            }
        })
        .await
        .clone()
}

pub async fn probe_media_info(path: &Path) -> Result<MediaProbeInfo, FluxError> {
    let ffprobe = locate_ffprobe().unwrap_or_else(|| "ffprobe".to_string());
    let mut cmd = Command::new(&ffprobe);
    apply_no_window_tokio(&mut cmd);
    cmd.args([
        "-v",
        "error",
        "-show_entries",
        "format=duration:stream=codec_type,codec_name",
        "-of",
        "json",
    ])
    .arg(path.to_string_lossy().as_ref())
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());

    let out = cmd
        .output()
        .await
        .map_err(|e| FluxError::Media(format!("Failed to run ffprobe: {e}")))?;

    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(FluxError::Media(format!("ffprobe failed: {err}")));
    }

    let json: serde_json::Value = serde_json::from_slice(&out.stdout)
        .map_err(|e| FluxError::Media(format!("Failed to parse ffprobe output: {e}")))?;

    let duration_secs = json
        .get("format")
        .and_then(|f| f.get("duration"))
        .and_then(|d| d.as_str())
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|d| *d > 0.0);

    let mut video_codec = None;
    let mut audio_codec = None;

    if let Some(streams) = json.get("streams").and_then(|s| s.as_array()) {
        for stream in streams {
            let codec_type = stream.get("codec_type").and_then(|v| v.as_str());
            let codec_name = stream
                .get("codec_name")
                .and_then(|v| v.as_str())
                .map(|s| s.to_lowercase());
            match codec_type {
                Some("video") if video_codec.is_none() => video_codec = codec_name,
                Some("audio") if audio_codec.is_none() => audio_codec = codec_name,
                _ => {}
            }
        }
    }

    Ok(MediaProbeInfo {
        duration_secs,
        video_codec,
        audio_codec,
    })
}

pub fn extract_ffmpeg_error(stderr_lines: &[String]) -> String {
    let important: Vec<&str> = stderr_lines
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .filter(|s| {
            let lower = s.to_lowercase();
            lower.contains("error")
                || lower.contains("invalid")
                || lower.contains("failed")
                || lower.contains("no such")
                || lower.contains("unable")
                || lower.contains("not found")
                || lower.contains("not supported")
                || lower.contains("could not")
        })
        .collect();

    if !important.is_empty() {
        let start = important.len().saturating_sub(4);
        return important[start..].join(" | ");
    }

    let tail: Vec<&str> = stderr_lines
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .rev()
        .take(3)
        .collect();
    if tail.is_empty() {
        "FFmpeg exited with a non-zero status.".to_string()
    } else {
        tail.into_iter().rev().collect::<Vec<_>>().join(" | ")
    }
}

/// Embeds a thumbnail image into MP4, MKV, MP3, or M4A as cover art (`attached_pic`)
/// so Windows Explorer displays it.
pub async fn embed_thumbnail_in_media(
    media_path: &Path,
    thumbnail_path: &Path,
) -> Result<(), FluxError> {
    if !media_path.is_file() || !thumbnail_path.is_file() {
        return Err(FluxError::InvalidPath(
            "Media or thumbnail file does not exist".into(),
        ));
    }

    let ext = media_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    if !matches!(ext.as_str(), "mp4" | "mkv" | "mp3" | "m4a") {
        return Ok(());
    }

    let parent = media_path
        .parent()
        .ok_or_else(|| FluxError::InvalidPath("Media file has no parent directory".into()))?;
    let stem = media_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("media");
    let tmp_path = parent.join(format!("{stem}.thumb_tmp.{ext}"));

    let ffmpeg = locate_ffmpeg();
    let mut cmd = Command::new(&ffmpeg);
    apply_no_window_tokio(&mut cmd);

    let media_str = media_path.to_string_lossy().to_string();
    let thumb_str = thumbnail_path.to_string_lossy().to_string();
    let tmp_str = tmp_path.to_string_lossy().to_string();

    let mut args: Vec<String> = vec!["-y".into(), "-nostdin".into(), "-i".into(), media_str];

    match ext.as_str() {
        "mp4" => {
            args.extend([
                "-i".into(),
                thumb_str,
                "-map".into(),
                "0".into(),
                "-map".into(),
                "1".into(),
                "-c".into(),
                "copy".into(),
                "-disposition:v:1".into(),
                "attached_pic".into(),
                "-movflags".into(),
                "+faststart".into(),
                tmp_str,
            ]);
        }
        "m4a" => {
            args.extend([
                "-i".into(),
                thumb_str,
                "-map".into(),
                "0".into(),
                "-map".into(),
                "1".into(),
                "-c".into(),
                "copy".into(),
                "-disposition:v:0".into(),
                "attached_pic".into(),
                "-movflags".into(),
                "+faststart".into(),
                tmp_str,
            ]);
        }
        "mp3" => {
            args.extend([
                "-i".into(),
                thumb_str,
                "-map".into(),
                "0:0".into(),
                "-map".into(),
                "1:0".into(),
                "-c".into(),
                "copy".into(),
                "-id3v2_version".into(),
                "3".into(),
                "-metadata:s:v".into(),
                "title=Album cover".into(),
                "-metadata:s:v".into(),
                "comment=Cover (front)".into(),
                tmp_str,
            ]);
        }
        "mkv" => {
            let thumb_ext = thumbnail_path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("jpg")
                .to_lowercase();
            let mime = if thumb_ext == "png" {
                "image/png"
            } else {
                "image/jpeg"
            };
            args.extend([
                "-c".into(),
                "copy".into(),
                "-attach".into(),
                thumb_str,
                "-metadata:s:t".into(),
                format!("mimetype={mime}"),
                tmp_str,
            ]);
        }
        _ => return Ok(()),
    }

    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());

    let out = cmd
        .output()
        .await
        .map_err(|e| FluxError::Media(format!("Failed to run ffmpeg for thumbnail: {e}")))?;

    if out.status.success() && tmp_path.is_file() {
        std::fs::rename(&tmp_path, media_path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp_path);
            FluxError::Internal(e.to_string())
        })?;
        Ok(())
    } else {
        let _ = std::fs::remove_file(&tmp_path);
        let stderr = String::from_utf8_lossy(&out.stderr);
        let lines: Vec<String> = stderr.lines().map(String::from).collect();
        Err(FluxError::Media(format!(
            "Failed to embed thumbnail: {}",
            extract_ffmpeg_error(&lines)
        )))
    }
}
