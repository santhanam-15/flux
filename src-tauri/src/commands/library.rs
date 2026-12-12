use std::process::Command;
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

use crate::core::errors::FluxError;
use crate::core::models::LibraryEntry;
use crate::core::state::AppState;
use crate::core::validation::{normalize_windows_path, validate_existing_file};
use crate::storage::{library as lib_store, settings as settings_store};

#[tauri::command]
pub async fn get_library(state: State<'_, AppState>) -> Result<Vec<LibraryEntry>, FluxError> {
    let limit = settings_store::load_settings(&state.db)
        .map(|s| s.library_history_limit)
        .unwrap_or(100);
    lib_store::list_library_entries(&state.db, limit)
}

#[tauri::command]
pub async fn clear_library(state: State<'_, AppState>) -> Result<u64, FluxError> {
    lib_store::clear_library_entries(&state.db)
}

#[tauri::command]
pub async fn reveal_in_folder(path: String) -> Result<(), FluxError> {
    let valid = validate_existing_file(&path)?;
    let normalized = normalize_windows_path(&valid);

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let clean = normalized.trim_start_matches(r"\\?\");
        Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{clean}\""))
            .spawn()
            .map_err(|e| FluxError::Internal(format!("Failed to open Explorer: {e}")))?;
    }
    #[cfg(not(windows))]
    {
        let _ = normalized;
    }
    Ok(())
}

#[tauri::command]
pub async fn browse_folder(app: AppHandle) -> Result<Option<String>, FluxError> {
    let picked = tokio::task::spawn_blocking(move || app.dialog().file().blocking_pick_folder())
        .await
        .map_err(|e| FluxError::Internal(format!("Dialog task failed: {e}")))?;

    Ok(picked.map(|p| p.to_string()))
}

#[tauri::command]
pub async fn browse_file(app: AppHandle) -> Result<Option<String>, FluxError> {
    let picked = tokio::task::spawn_blocking(move || {
        app.dialog()
            .file()
            .add_filter(
                "Media Files",
                &[
                    "mp4", "mkv", "webm", "mov", "avi", "flv", "wmv", "mp3", "m4a", "flac", "wav",
                    "opus", "ogg",
                ],
            )
            .blocking_pick_file()
    })
    .await
    .map_err(|e| FluxError::Internal(format!("Dialog task failed: {e}")))?;

    Ok(picked.map(|p| p.to_string()))
}
