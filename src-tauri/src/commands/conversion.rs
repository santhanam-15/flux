use std::path::PathBuf;
use tauri::{AppHandle, State};

use crate::core::errors::FluxError;
use crate::core::models::ConversionRequest;
use crate::core::state::AppState;
use crate::media::ffmpeg::{detect_gpu_encoders, embed_thumbnail_in_media, GpuEncoderInfo};

#[tauri::command]
pub async fn convert_media(
    app: AppHandle,
    state: State<'_, AppState>,
    request: ConversionRequest,
) -> Result<String, FluxError> {
    state.conversions.start_conversion(app, request).await
}

#[tauri::command]
pub async fn cancel_conversion(
    state: State<'_, AppState>,
    conversion_id: String,
) -> Result<(), FluxError> {
    state.conversions.cancel_conversion(&conversion_id).await
}

#[tauri::command]
pub async fn get_gpu_encoders() -> Result<GpuEncoderInfo, FluxError> {
    Ok(detect_gpu_encoders().await)
}

#[tauri::command]
pub async fn embed_thumbnail(
    media_path: String,
    thumbnail_path: String,
) -> Result<(), FluxError> {
    embed_thumbnail_in_media(&PathBuf::from(media_path), &PathBuf::from(thumbnail_path)).await
}
