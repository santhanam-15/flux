use tauri::{AppHandle, State};

use crate::core::errors::FluxError;
use crate::core::events::{emit, names};
use crate::core::models::{AppSettings, EngineInfo, EngineStatus, NetworkProfile};
use crate::core::state::AppState;
use crate::integrations::browser::is_browser_extension_connected;
use crate::media::ffmpeg::check_ffmpeg_health;
use crate::storage::{library as lib_store, settings as settings_store};

#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> Result<AppSettings, FluxError> {
    settings_store::load_settings(&state.db)
}

#[tauri::command]
pub async fn update_settings(
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<AppSettings, FluxError> {
    settings_store::save_settings(&state.db, &settings)?;
    let _ = lib_store::prune_library_entries(&state.db, settings.library_history_limit.clamp(10, 1000));
    state.clipboard.set_enabled(settings.clipboard_monitoring);
    state
        .downloads
        .set_max_parallel(settings.parallel_downloads)
        .await;
    state
        .bandwidth
        .set_limit(settings.bandwidth_limit_kbps, settings.network_profile.clone())
        .await;
    Ok(settings)
}

#[tauri::command]
pub async fn get_engine_status(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<EngineStatus, FluxError> {
    let yt_dlp = state.extractor.check_health().await;
    let ffmpeg = check_ffmpeg_health().await;
    let status = EngineStatus {
        rust_backend: EngineInfo {
            available: true,
            version: Some(env!("CARGO_PKG_VERSION").to_string()),
            message: "Connected".into(),
        },
        yt_dlp,
        ffmpeg,
        browser_extension_connected: is_browser_extension_connected(),
    };
    emit(&app, names::ENGINE_STATUS, status.clone());
    Ok(status)
}

#[tauri::command]
pub async fn set_bandwidth_limit(
    state: State<'_, AppState>,
    limit_kbps: Option<u64>,
    profile: NetworkProfile,
) -> Result<AppSettings, FluxError> {
    let mut settings = settings_store::load_settings(&state.db)?;
    settings.bandwidth_limit_kbps = limit_kbps;
    settings.network_profile = profile.clone();
    settings_store::save_settings(&state.db, &settings)?;
    let _ = lib_store::prune_library_entries(&state.db, settings.library_history_limit.clamp(10, 1000));
    state.bandwidth.set_limit(limit_kbps, profile).await;
    Ok(settings)
}

#[tauri::command]
pub async fn set_parallel_downloads(
    state: State<'_, AppState>,
    count: u8,
) -> Result<AppSettings, FluxError> {
    let clamped = count.clamp(1, 5);
    let mut settings = settings_store::load_settings(&state.db)?;
    settings.parallel_downloads = clamped;
    settings_store::save_settings(&state.db, &settings)?;
    let _ = lib_store::prune_library_entries(&state.db, settings.library_history_limit.clamp(10, 1000));
    state.downloads.set_max_parallel(clamped).await;
    Ok(settings)
}
