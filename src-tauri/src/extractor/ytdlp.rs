use async_trait::async_trait;
use serde_json::Value;
use std::collections::HashSet;
use std::process::Stdio;
use tokio::process::Command;

use crate::core::errors::FluxError;
use crate::core::models::{
    AudioFormat, EngineInfo, MediaMetadata, PlaylistItem, PlaylistMetadata, SubtitleTrack,
    VideoFormat,
};
use crate::core::validation::{apply_no_window_tokio, validate_http_url};
use crate::extractor::provider::ExtractorProvider;

pub struct YtDlpProvider {
    bin: String,
}

impl YtDlpProvider {
    pub fn new() -> Self {
        Self {
            bin: Self::locate_binary(),
        }
    }

    fn locate_binary() -> String {
        if let Ok(exe_dir) = std::env::current_exe() {
            if let Some(parent) = exe_dir.parent() {
                let candidate = parent.join("yt-dlp.exe");
                if candidate.is_file() {
                    return candidate.to_string_lossy().to_string();
                }
            }
        }
        "yt-dlp".to_string()
    }

    async fn run_json(&self, args: &[&str]) -> Result<Value, FluxError> {
        let mut cmd = Command::new(&self.bin);
        apply_no_window_tokio(&mut cmd);
        cmd.args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let output = cmd.output().await.map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                FluxError::MissingBinary(format!("yt-dlp not found ({}): {e}", self.bin))
            } else {
                FluxError::Extractor(format!("Failed to execute yt-dlp: {e}"))
            }
        })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let msg = stderr
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("yt-dlp exited with an error");
            return Err(FluxError::Extractor(msg.to_string()));
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        serde_json::from_str(&stdout)
            .map_err(|e| FluxError::Extractor(format!("Failed to parse yt-dlp JSON: {e}")))
    }
}

#[async_trait]
impl ExtractorProvider for YtDlpProvider {
    fn binary_path(&self) -> String {
        self.bin.clone()
    }

    async fn check_health(&self) -> EngineInfo {
        let mut cmd = Command::new(&self.bin);
        apply_no_window_tokio(&mut cmd);
        cmd.arg("--version")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        match cmd.output().await {
            Ok(out) if out.status.success() => {
                let ver = String::from_utf8_lossy(&out.stdout).trim().to_string();
                EngineInfo {
                    available: true,
                    version: Some(ver),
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

    async fn inspect_media(&self, url: &str) -> Result<MediaMetadata, FluxError> {
        let parsed = validate_http_url(url)?;
        let json = self
            .run_json(&[
                "--dump-single-json",
                "--no-playlist",
                "--no-warnings",
                "--skip-download",
                parsed.as_str(),
            ])
            .await?;

        Ok(parse_media_metadata(parsed.as_str(), &json))
    }

    async fn inspect_playlist(&self, url: &str) -> Result<PlaylistMetadata, FluxError> {
        let parsed = validate_http_url(url)?;
        let json = self
            .run_json(&[
                "--dump-single-json",
                "--flat-playlist",
                "--no-warnings",
                "--skip-download",
                parsed.as_str(),
            ])
            .await?;

        let title = json
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("Playlist")
            .to_string();

        let mut items = Vec::new();
        if let Some(entries) = json.get("entries").and_then(|v| v.as_array()) {
            for (idx, entry) in entries.iter().enumerate() {
                let id = entry
                    .get("id")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| format!("item-{idx}"));
                let item_title = entry
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or("[Unavailable item]")
                    .to_string();
                let item_url = entry
                    .get("webpage_url")
                    .or_else(|| entry.get("url"))
                    .and_then(|v| v.as_str())
                    .map(|s| {
                        if s.starts_with("http") {
                            s.to_string()
                        } else {
                            format!("https://www.youtube.com/watch?v={s}")
                        }
                    })
                    .unwrap_or_default();
                let duration_seconds = entry.get("duration").and_then(|v| v.as_u64());
                let available = !item_url.is_empty()
                    && item_title != "[Private video]"
                    && item_title != "[Deleted video]";

                items.push(PlaylistItem {
                    id,
                    url: item_url,
                    title: item_title,
                    duration_seconds,
                    available,
                });
            }
        }

        Ok(PlaylistMetadata { title, items })
    }
}

pub fn parse_media_metadata(url: &str, json: &Value) -> MediaMetadata {
    let media_id = json.get("id").and_then(|v| v.as_str()).map(String::from);
    let title = json
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("Untitled Media")
        .to_string();
    let uploader = json
        .get("uploader")
        .or_else(|| json.get("channel"))
        .and_then(|v| v.as_str())
        .map(String::from);
    let duration_seconds = json.get("duration").and_then(|v| v.as_u64());
    let thumbnail_url = json
        .get("thumbnail")
        .and_then(|v| v.as_str())
        .map(String::from);

    let mut video_formats = Vec::new();
    let mut audio_formats = Vec::new();
    let mut seen_video = HashSet::new();
    let mut seen_audio = HashSet::new();

    if let Some(formats) = json.get("formats").and_then(|v| v.as_array()) {
        // Find best audio to estimate combined size for video-only streams
        let best_audio_size = formats
            .iter()
            .filter(|f| {
                f.get("vcodec").and_then(|v| v.as_str()) == Some("none")
                    && f.get("acodec").and_then(|v| v.as_str()) != Some("none")
            })
            .filter_map(|f| {
                f.get("filesize")
                    .or_else(|| f.get("filesize_approx"))
                    .and_then(|v| v.as_u64())
            })
            .max()
            .unwrap_or(0);

        for f in formats.iter().rev() {
            let format_id = match f.get("format_id").and_then(|v| v.as_str()) {
                Some(id) => id.to_string(),
                None => continue,
            };
            let ext = f
                .get("ext")
                .and_then(|v| v.as_str())
                .unwrap_or("mp4")
                .to_string();
            let vcodec = f.get("vcodec").and_then(|v| v.as_str()).unwrap_or("none");
            let acodec = f.get("acodec").and_then(|v| v.as_str()).unwrap_or("none");
            let size = f
                .get("filesize")
                .or_else(|| f.get("filesize_approx"))
                .and_then(|v| v.as_u64())
                .or_else(|| {
                    let tbr = f
                        .get("tbr")
                        .or_else(|| f.get("vbr"))
                        .and_then(|v| v.as_f64())?;
                    let dur = duration_seconds? as f64;
                    Some(((tbr * 1000.0 / 8.0) * dur) as u64)
                });

            if vcodec != "none" {
                let height = f.get("height").and_then(|v| v.as_u64()).map(|h| h as u32);
                if let Some(h) = height {
                    let key = (h, ext.clone());
                    if seen_video.insert(key) {
                        let combined_id = if acodec == "none" {
                            format!("{format_id}+bestaudio/best")
                        } else {
                            format_id
                        };
                        let est = size.map(|s| if acodec == "none" { s + best_audio_size } else { s });
                        let fps = f.get("fps").and_then(|v| v.as_f64()).map(|n| n.round() as u32);
                        video_formats.push(VideoFormat {
                            format_id: combined_id,
                            quality_label: format!("{h}p"),
                            ext,
                            estimated_size: est,
                            is_best: false,
                            height: Some(h),
                            fps,
                        });
                    }
                }
            } else if acodec != "none" {
                let abr = f.get("abr").and_then(|v| v.as_f64());
                let kbps = abr.map(|a| a.round() as u32).unwrap_or(128);
                let key = (kbps, ext.clone());
                if seen_audio.insert(key) {
                    audio_formats.push(AudioFormat {
                        format_id,
                        quality_label: format!("{kbps} kbps"),
                        ext,
                        estimated_size: size,
                        is_best: false,
                        abr,
                    });
                }
            }
        }
    }

    video_formats.sort_by(|a, b| b.height.cmp(&a.height));
    if let Some(first) = video_formats.first_mut() {
        first.is_best = true;
    }

    audio_formats.sort_by(|a, b| {
        b.abr
            .partial_cmp(&a.abr)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    if let Some(first) = audio_formats.first_mut() {
        first.is_best = true;
    }

    let mut subtitles = Vec::new();
    let mut seen_subs = HashSet::new();
    for (field, is_auto) in [("subtitles", false), ("automatic_captions", true)] {
        if let Some(map) = json.get(field).and_then(|v| v.as_object()) {
            for (code, tracks) in map {
                if code == "live_chat" {
                    continue;
                }
                if seen_subs.insert((code.clone(), is_auto)) {
                    let name = tracks
                        .as_array()
                        .and_then(|arr| arr.first())
                        .and_then(|t| t.get("name"))
                        .and_then(|n| n.as_str())
                        .unwrap_or(code)
                        .to_string();
                    subtitles.push(SubtitleTrack {
                        code: code.clone(),
                        name,
                        is_auto,
                    });
                }
            }
        }
    }

    MediaMetadata {
        url: url.to_string(),
        media_id,
        title,
        uploader,
        duration_seconds,
        thumbnail_url,
        video_formats,
        audio_formats,
        subtitles,
    }
}
