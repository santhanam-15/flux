use tauri::{AppHandle, State};

use crate::core::errors::FluxError;
use crate::core::models::{DownloadJob, DownloadRequest};
use crate::core::state::AppState;
use crate::storage::jobs as job_store;

#[tauri::command]
pub async fn download_now(
    app: AppHandle,
    state: State<'_, AppState>,
    request: DownloadRequest,
) -> Result<DownloadJob, FluxError> {
    state.downloads.enqueue_job(&app, request, true).await
}

#[tauri::command]
pub async fn add_to_queue(
    app: AppHandle,
    state: State<'_, AppState>,
    request: DownloadRequest,
) -> Result<DownloadJob, FluxError> {
    state.downloads.enqueue_job(&app, request, false).await
}

#[tauri::command]
pub async fn get_download_queue(state: State<'_, AppState>) -> Result<Vec<DownloadJob>, FluxError> {
    job_store::list_jobs(&state.db)
}

#[tauri::command]
pub async fn pause_download(
    app: AppHandle,
    state: State<'_, AppState>,
    job_id: String,
) -> Result<DownloadJob, FluxError> {
    state.downloads.pause_job(&app, &job_id).await
}

#[tauri::command]
pub async fn resume_download(
    app: AppHandle,
    state: State<'_, AppState>,
    job_id: String,
) -> Result<DownloadJob, FluxError> {
    state.downloads.resume_job(&app, &job_id).await
}

#[tauri::command]
pub async fn cancel_download(
    app: AppHandle,
    state: State<'_, AppState>,
    job_id: String,
) -> Result<DownloadJob, FluxError> {
    state.downloads.cancel_job(&app, &job_id).await
}

#[tauri::command]
pub async fn retry_download(
    app: AppHandle,
    state: State<'_, AppState>,
    job_id: String,
) -> Result<DownloadJob, FluxError> {
    state.downloads.retry_job(&app, &job_id).await
}

#[tauri::command]
pub async fn remove_download(
    app: AppHandle,
    state: State<'_, AppState>,
    job_id: String,
) -> Result<(), FluxError> {
    state.downloads.remove_job(&app, &job_id).await
}

#[tauri::command]
pub async fn clear_completed_downloads(state: State<'_, AppState>) -> Result<u64, FluxError> {
    job_store::clear_completed_jobs(&state.db)
}

#[tauri::command]
pub async fn start_all_downloads(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<usize, FluxError> {
    state.downloads.start_all(&app).await
}

#[tauri::command]
pub async fn pause_all_downloads(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<usize, FluxError> {
    state.downloads.pause_all(&app).await
}
