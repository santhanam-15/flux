use serde::Serialize;
use tauri::{AppHandle, Emitter};

pub mod names {
    pub const METADATA_STARTED: &str = "metadata:started";
    pub const METADATA_COMPLETED: &str = "metadata:completed";
    pub const METADATA_FAILED: &str = "metadata:failed";

    pub const DOWNLOAD_QUEUED: &str = "download:queued";
    pub const DOWNLOAD_STARTED: &str = "download:started";
    pub const DOWNLOAD_PROGRESS: &str = "download:progress";
    pub const DOWNLOAD_PROGRESS_BATCH: &str = "download:progress-batch";
    pub const DOWNLOAD_PAUSED: &str = "download:paused";
    pub const DOWNLOAD_RESUMED: &str = "download:resumed";
    pub const DOWNLOAD_PROCESSING: &str = "download:processing";
    pub const DOWNLOAD_COMPLETED: &str = "download:completed";
    pub const DOWNLOAD_FAILED: &str = "download:failed";
    pub const DOWNLOAD_CANCELLED: &str = "download:cancelled";
    pub const DOWNLOAD_REMOVED: &str = "download:removed";

    pub const QUEUE_UPDATED: &str = "queue:updated";
    pub const PLAYLIST_LOADED: &str = "playlist:loaded";

    pub const CONVERSION_STARTED: &str = "conversion:started";
    pub const CONVERSION_PROGRESS: &str = "conversion:progress";
    pub const CONVERSION_COMPLETED: &str = "conversion:completed";
    pub const CONVERSION_FAILED: &str = "conversion:failed";

    pub const ENGINE_STATUS: &str = "engine:status";
    pub const NETWORK_STATUS: &str = "network:status";
    pub const CLIPBOARD_URL_DETECTED: &str = "clipboard:url-detected";
}

pub fn emit<T: Serialize + Clone>(app: &AppHandle, event: &str, payload: T) {
    let _ = app.emit(event, payload);
}
