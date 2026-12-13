use tauri::{AppHandle, State};

use crate::core::errors::FluxError;
use crate::core::events::{emit, names};
use crate::core::models::{DownloadJob, DownloadRequest, PlaylistMetadata, QueuePlaylistRequest};
use crate::core::state::AppState;

#[tauri::command]
pub async fn get_playlist_items(
    app: AppHandle,
    state: State<'_, AppState>,
    url: String,
) -> Result<PlaylistMetadata, FluxError> {
    let pl = state.extractor.inspect_playlist(&url).await?;
    emit(&app, names::PLAYLIST_LOADED, pl.clone());
    Ok(pl)
}

#[tauri::command]
pub async fn queue_playlist(
    app: AppHandle,
    state: State<'_, AppState>,
    request: QueuePlaylistRequest,
) -> Result<Vec<DownloadJob>, FluxError> {
    let (format_id, media_mode, format_ext, quality_label) = match request.quality_preset.as_str() {
        "audio" => ("bestaudio/best", "audio", "m4a", "Best audio"),
        "1080p" => ("bestvideo[height<=1080]+bestaudio/best[height<=1080]", "video", "mp4", "1080p"),
        "720p" => ("bestvideo[height<=720]+bestaudio/best[height<=720]", "video", "mp4", "720p"),
        _ => ("bestvideo+bestaudio/best", "video", "mp4", "Best available"),
    };

    let mut queued = Vec::new();
    for item in request.items {
        if !item.available || item.url.is_empty() {
            continue;
        }
        let dl_req = DownloadRequest {
            url: item.url,
            media_id: Some(item.id),
            title: item.title,
            media_mode: media_mode.into(),
            format_id: format_id.into(),
            quality_label: quality_label.into(),
            format_ext: format_ext.into(),
            estimated_size: None,
            subtitles_enabled: false,
            subtitle_mode: "off".into(),
            subtitle_language: "en".into(),
            subtitle_type: "both".into(),
            save_path: request.save_path.clone(),
            playlist_id: None,
            playlist_title: None,
            thumbnail_url: None,
            audio_format_id: None,
            audio_label: None,
            ceiling_height: None,
            container: None,
        };
        match state.downloads.enqueue_job(&app, dl_req, false).await {
            Ok(job) => queued.push(job),
            Err(FluxError::Duplicate(_)) => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(queued)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct DiskSpaceInfo {
    pub free_bytes: u64,
    pub drive_label: String,
}

#[tauri::command]
pub async fn get_free_disk_space(path: String) -> Result<DiskSpaceInfo, FluxError> {
    let trimmed = path.trim();
    let target = if trimmed.is_empty() {
        std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\".to_string())
    } else {
        trimmed.to_string()
    };

    let drive_label = target
        .chars()
        .take(2)
        .collect::<String>()
        .to_uppercase();

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::ffi::OsStrExt;
        extern "system" {
            fn GetDiskFreeSpaceExW(
                lpDirectoryName: *const u16,
                lpFreeBytesAvailableToCaller: *mut u64,
                lpTotalNumberOfBytes: *mut u64,
                lpTotalNumberOfFreeBytes: *mut u64,
            ) -> i32;
        }

        let wide: Vec<u16> = std::ffi::OsStr::new(&target)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut free_bytes_available: u64 = 0;
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                wide.as_ptr(),
                &mut free_bytes_available,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if ok != 0 {
            return Ok(DiskSpaceInfo {
                free_bytes: free_bytes_available,
                drive_label,
            });
        }
    }

    Ok(DiskSpaceInfo {
        free_bytes: 0,
        drive_label,
    })
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct LazyFormatItem {
    pub height: Option<u32>,
    pub ext: String,
    pub filesize: Option<u64>,
    pub approx: Option<u64>,
    pub vcodec: Option<String>,
    pub acodec: Option<String>,
    pub tbr: Option<f64>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct LazyVideoFormats {
    pub video_id: String,
    pub status: String,
    pub formats: Vec<LazyFormatItem>,
    pub error: Option<String>,
}

static LAZY_FORMAT_SEMAPHORE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(3);

#[tauri::command]
pub async fn fetch_video_formats_lazy(
    state: State<'_, AppState>,
    url: String,
    video_id: String,
) -> Result<LazyVideoFormats, FluxError> {
    let _permit = LAZY_FORMAT_SEMAPHORE
        .acquire()
        .await
        .map_err(|e| FluxError::Internal(format!("Semaphore error: {e}")))?;

    let ytdlp_bin = state.downloads.ytdlp_bin();
    let mut cmd = tokio::process::Command::new(ytdlp_bin);
    crate::core::validation::apply_no_window_tokio(&mut cmd);
    cmd.args(["-J", "--no-playlist", "--no-warnings", &url]);

    let output = match cmd.output().await {
        Ok(o) => o,
        Err(e) => {
            return Ok(LazyVideoFormats {
                video_id,
                status: "error".into(),
                formats: vec![],
                error: Some(format!("Failed to run yt-dlp: {e}")),
            });
        }
    };

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Ok(LazyVideoFormats {
            video_id,
            status: "error".into(),
            formats: vec![],
            error: Some(if err.is_empty() {
                "Video unavailable".into()
            } else {
                err
            }),
        });
    }

    let json: serde_json::Value = match serde_json::from_slice(&output.stdout) {
        Ok(v) => v,
        Err(e) => {
            return Ok(LazyVideoFormats {
                video_id,
                status: "error".into(),
                formats: vec![],
                error: Some(format!("Invalid JSON: {e}")),
            });
        }
    };

    let mut formats = Vec::new();
    if let Some(arr) = json.get("formats").and_then(|v| v.as_array()) {
        for f in arr {
            let height = f.get("height").and_then(|v| v.as_u64()).map(|h| h as u32);
            let ext = f
                .get("ext")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let filesize = f.get("filesize").and_then(|v| v.as_u64());
            let approx = f.get("filesize_approx").and_then(|v| v.as_u64());
            let vcodec = f
                .get("vcodec")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let acodec = f
                .get("acodec")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let tbr = f.get("tbr").and_then(|v| v.as_f64());

            formats.push(LazyFormatItem {
                height,
                ext,
                filesize,
                approx,
                vcodec,
                acodec,
                tbr,
            });
        }
    }

    Ok(LazyVideoFormats {
        video_id,
        status: "ready".into(),
        formats,
        error: None,
    })
}
