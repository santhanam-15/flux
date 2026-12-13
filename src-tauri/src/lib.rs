pub mod commands;
pub mod core;
pub mod downloader;
pub mod extractor;
pub mod integrations;
pub mod media;
pub mod network;
pub mod storage;

use tauri::Manager;

use crate::core::state::AppState;
use crate::storage::database::{default_db_path, Database};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .expect("Failed to resolve Tauri app data directory");
            let db = Database::open(&default_db_path(data_dir))
                .expect("Failed to open SQLite database");
            let state = AppState::init(db).expect("Failed to initialize AppState");

            state.downloads.spawn_scheduler(app.handle().clone());
            state.clipboard.spawn(app.handle().clone());

            app.manage(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::metadata::inspect_media,
            commands::metadata::get_available_formats,
            commands::metadata::get_subtitles,
            commands::downloads::download_now,
            commands::downloads::add_to_queue,
            commands::downloads::get_download_queue,
            commands::downloads::pause_download,
            commands::downloads::resume_download,
            commands::downloads::cancel_download,
            commands::downloads::retry_download,
            commands::downloads::remove_download,
            commands::downloads::clear_completed_downloads,
            commands::downloads::start_all_downloads,
            commands::downloads::pause_all_downloads,
            commands::playlists::get_playlist_items,
            commands::playlists::queue_playlist,
            commands::playlists::get_free_disk_space,
            commands::playlists::fetch_video_formats_lazy,
            commands::library::get_library,
            commands::library::clear_library,
            commands::library::reveal_in_folder,
            commands::library::browse_folder,
            commands::library::browse_file,
            commands::conversion::convert_media,
            commands::conversion::cancel_conversion,
            commands::conversion::get_gpu_encoders,
            commands::conversion::embed_thumbnail,
            commands::settings::get_settings,
            commands::settings::update_settings,
            commands::settings::get_engine_status,
            commands::settings::set_bandwidth_limit,
            commands::settings::set_parallel_downloads,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Flux");
}
