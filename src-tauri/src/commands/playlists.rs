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
        };
        match state.downloads.enqueue_job(&app, dl_req, false).await {
            Ok(job) => queued.push(job),
            Err(FluxError::Duplicate(_)) => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(queued)
}
