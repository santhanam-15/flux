use tauri::{AppHandle, State};

use crate::core::errors::FluxError;
use crate::core::events::{emit, names};
use crate::core::models::{FormatCollection, MediaMetadata, SubtitleTrack};
use crate::core::state::AppState;

#[tauri::command]
pub async fn inspect_media(
    app: AppHandle,
    state: State<'_, AppState>,
    url: String,
) -> Result<MediaMetadata, FluxError> {
    emit(&app, names::METADATA_STARTED, serde_json::json!({ "url": url }));
    match state.extractor.inspect_media(&url).await {
        Ok(meta) => {
            emit(&app, names::METADATA_COMPLETED, meta.clone());
            Ok(meta)
        }
        Err(err) => {
            emit(&app, names::METADATA_FAILED, err.clone());
            Err(err)
        }
    }
}

#[tauri::command]
pub async fn get_available_formats(
    state: State<'_, AppState>,
    url: String,
) -> Result<FormatCollection, FluxError> {
    let meta = state.extractor.inspect_media(&url).await?;
    Ok(FormatCollection {
        video_formats: meta.video_formats,
        audio_formats: meta.audio_formats,
    })
}

#[tauri::command]
pub async fn get_subtitles(
    state: State<'_, AppState>,
    url: String,
) -> Result<Vec<SubtitleTrack>, FluxError> {
    let meta = state.extractor.inspect_media(&url).await?;
    Ok(meta.subtitles)
}
