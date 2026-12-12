use tauri::{AppHandle, State};

use crate::core::errors::FluxError;
use crate::core::models::ConversionRequest;
use crate::core::state::AppState;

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
