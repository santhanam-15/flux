# Playlist Downloading Architecture

This document explains how playlist inspection, selection, queueing, and downloading currently work across the frontend and Rust/Tauri backend.

## 1. Frontend UI Flow

### Views & Elements
- **HTML (`frontend/index.html`)**: The Playlists view (`#view-playlists`, lines 263–298) provides:
  - `#playlist-url-input` and `#load-playlist-btn` to fetch playlist metadata.
  - `#playlist-select-all` checkbox and `#playlist-summary-title` to toggle and display item counts.
  - `#playlist-quality-select` with presets: `best` ("Best available (MP4)"), `1080p`, `720p`, and `audio` ("Audio only (M4A/MP3)").
  - `#queue-playlist-btn` to enqueue selected items.
  - `#playlist-items-list` to render individual playlist entries.
- **State (`frontend/assets/js/state.js`)**:
  - `state.playlist`: Holds the loaded `PlaylistMetadata` object (`{ title, items }`).
  - `state.playlistSelectedIds`: A `Set` of selected item IDs.
- **Module (`frontend/assets/js/modules/playlists.js`)**:
  1. **Loading**: Clicking `#load-playlist-btn` validates the URL is non-empty, disables the button, and calls `api.getPlaylistItems(url)`. On success, it stores the result in `state.playlist`, pre-selects all items where `item.available !== false` into `state.playlistSelectedIds`, and renders the list.
  2. **Selection**: Individual row checkboxes and `#playlist-select-all` update `state.playlistSelectedIds` and re-render. Unavailable items (`item.available === false`) have disabled checkboxes and show `"Unavailable"` instead of duration.
  3. **Queueing**: Clicking `#queue-playlist-btn` filters `state.playlist.items` to those in `state.playlistSelectedIds`, calls `api.queuePlaylist({ items: selectedItems, quality_preset: qualitySelect.value, save_path: state.settings.default_save_path })`, shows a toast with the queued count, and navigates to the `downloads` view.
- **API Bridge (`frontend/assets/js/api.js`)**:
  - `api.getPlaylistItems(url)` invokes Tauri command `get_playlist_items`.
  - `api.queuePlaylist(request)` invokes Tauri command `queue_playlist`.

## 2. Backend Tauri Commands (`src-tauri/src/commands/playlists.rs`)

- **`get_playlist_items(app, state, url)`**:
  - Calls `state.extractor.inspect_playlist(&url).await?`.
  - Emits a `PLAYLIST_LOADED` event with the `PlaylistMetadata` payload and returns it to the frontend.
- **`queue_playlist(app, state, request: QueuePlaylistRequest)`**:
  - Maps `request.quality_preset` to `(format_id, media_mode, format_ext, quality_label)`:
    - `"audio"` → `("bestaudio/best", "audio", "m4a", "Best audio")`
    - `"1080p"` → `("bestvideo[height<=1080]+bestaudio/best[height<=1080]", "video", "mp4", "1080p")`
    - `"720p"` → `("bestvideo[height<=720]+bestaudio/best[height<=720]", "video", "mp4", "720p")`
    - `_` (default/`"best"`) → `("bestvideo+bestaudio/best", "video", "mp4", "Best available")`
  - Iterates over `request.items`, skipping any item where `!item.available || item.url.is_empty()`.
  - Builds a `DownloadRequest` per item and calls `state.downloads.enqueue_job(&app, dl_req, false).await`.
  - Duplicate errors (`FluxError::Duplicate(_)`) are silently skipped (`continue`); any other error aborts and returns `Err(e)`.

## 3. yt-dlp Extraction (`src-tauri/src/extractor/ytdlp.rs`)

- **`inspect_playlist(&self, url: &str)`** (lines 119–178):
  - Validates the URL via `validate_http_url(url)`.
  - Runs `yt-dlp` with `--dump-single-json --flat-playlist --no-warnings --skip-download <url>`.
  - Extracts top-level `title` (defaulting to `"Playlist"`).
  - Iterates over `json["entries"]` and constructs `PlaylistItem` structs:
    - `id`: `entry["id"]` or fallback `"item-{idx}"`.
    - `title`: `entry["title"]` or `"[Unavailable item]"`.
    - `url`: `entry["webpage_url"]` or `entry["url"]`; if it does not start with `"http"`, it is formatted as `https://www.youtube.com/watch?v={s}`.
    - `duration_seconds`: `entry["duration"]`.
    - `available`: `true` only if `item_url` is non-empty and `item_title` is neither `"[Private video]"` nor `"[Deleted video]"`.

## 4. Queueing & Downloading (`src-tauri/src/downloader/manager.rs`)

- **`enqueue_job(&self, app, req, immediate)`** (lines 219–290+):
  - Validates the item URL and `save_path`.
  - If `req.playlist_title` is `Some(...)` and non-empty, appends a sanitized subdirectory (`save_dir.join(sanitize_filename(trimmed))`).
  - Checks `settings.duplicate_warning`; if enabled, calls `job_store::find_duplicate` on `(url, media_id, format_id)` and returns `FluxError::Duplicate` if a match exists.
  - Creates a `DownloadJob` with `JobStatus::Queued`, `priority: 0` (since `immediate` is `false`), and `max_attempts: 6`, persists it, and schedules it for execution by the download worker pool.

## 5. Current Limitations & Gaps

1. **Playlist Subfolder Not Used by `queue_playlist`**: `DownloadManager::enqueue_job` supports creating a playlist-named subdirectory when `req.playlist_title` is provided, but `queue_playlist` in `src-tauri/src/commands/playlists.rs` hardcodes `playlist_id: None` and `playlist_title: None`. All playlist items are saved directly into `save_path`.
2. **No Subtitle or Thumbnail Support**: `queue_playlist` hardcodes `subtitles_enabled: false`, `subtitle_mode: "off"`, and `thumbnail_url: None`.
3. **YouTube-Centric Fallback URL**: In `ytdlp.rs`, non-HTTP `url` fields from `--flat-playlist` are assumed to be YouTube video IDs (`https://www.youtube.com/watch?v={s}`).
4. **Silent Duplicate Skipping**: `queue_playlist` skips `FluxError::Duplicate` without reporting how many items were skipped vs. newly queued.
5. **Sequential Enqueueing**: `queue_playlist` awaits `enqueue_job` one item at a time in a loop; an unexpected error mid-loop aborts remaining items without rolling back already-queued ones.
