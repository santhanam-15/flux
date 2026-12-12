# Flux — Project Architecture

> **Note:** `flux_windows_frontend.html` was not present in the workspace (`D:\I FILES\projects\youtube`). The frontend architecture and UI layout are derived directly from the detailed specification in Sections 1 and 2 of the project instructions.

## 1. High-Level System Overview

**Flux** is a modular Windows desktop media downloader and converter built with **Tauri v2**, a **Rust** asynchronous backend (**Tokio**), **SQLite** (`rusqlite` with bundled SQLite), **yt-dlp** (behind a replaceable `ExtractorProvider` trait), **FFmpeg** (for muxing, remuxing, transcoding, compression, and subtitle conversion), and a vanilla **HTML/CSS/JavaScript** frontend styled in a Windows Fluent-inspired design.

```
┌──────────────────────────────────────────────────────────────────────┐
│                        Frontend (WebView2)                           │
│  index.html + CSS (themes, layout, components)                       │
│  ES Modules: app.js ─► navigation.js ─► modules/{downloads,queue,    │
│              playlists,library,convert,settings}.js                  │
│  Single IPC Boundary: api.js + events.js + state.js                  │
└───────────────────────────────┬──────────────────────────────────────┘
                                │ Tauri Commands (invoke) & Typed Events
┌───────────────────────────────▼──────────────────────────────────────┐
│                       Rust Backend (src-tauri)                       │
│  commands/   ─ Thin Tauri command handlers (validation + dispatch)   │
│  core/       ─ Shared models, FluxError, AppState, typed event emit  │
│  extractor/  ─ ExtractorProvider trait + YtDlpProvider               │
│  downloader/ ─ DownloadManager, Queue, Scheduler, Progress, Retry    │
│  media/      ─ FFmpeg runner, ConversionService, SubtitleProcessor   │
│  network/    ─ BandwidthManager (aggregate shared rate coordinator)  │
│  storage/    ─ SQLite (jobs, library, settings, migrations)          │
│  integrations/ ─ ClipboardMonitor + BrowserIntegration foundation    │
└───────────────────────────────┬──────────────────────────────────────┘
                                │ Safe Process Execution (CREATE_NO_WINDOW)
                    ┌───────────┴───────────┐
                    ▼                       ▼
                 yt-dlp                  ffmpeg
```

---

## 2. Strict Frontend / Backend Separation

- **Frontend (`frontend/`)**:
  - Owns DOM rendering, navigation, UI state, theme switching (Dark default / Light), keyboard shortcuts (`Ctrl+L`), drag-and-drop URL handling, form validation, and toast notifications.
  - **Zero** business logic, **zero** yt-dlp/FFmpeg stdout parsing, and **zero** scattered `window.__TAURI__` calls.
  - All backend communication goes exclusively through `frontend/assets/js/api.js` and `frontend/assets/js/events.js`.
  - Runs independently in a browser with a built-in Mock API transport when Tauri IPC is absent, enabling standalone UI testing.

- **Backend (`src-tauri/src/`)**:
  - Owns all URL/path validation, process execution, metadata extraction, download scheduling, bandwidth allocation, FFmpeg conversion, SQLite persistence, duplicate detection, and file verification.
  - Translates raw `yt-dlp` and `ffmpeg` output into strongly typed Rust structs and Tauri events.

---

## 3. Frontend Module Mapping

| UI Section / Feature | Frontend Module | Responsibilities |
|---|---|---|
| Shell, Theme, Toasts, Shortcuts (`Ctrl+L`), Drag-Drop | `assets/js/app.js` | Bootstrap, theme management, global shortcuts, drag-and-drop URL capture, toast notifications |
| Sidebar Navigation (5 sections) | `assets/js/navigation.js` | Active view switching (`downloads`, `playlists`, `library`, `convert`, `settings`) |
| Central API Abstraction | `assets/js/api.js` | Single Tauri `invoke` wrapper with automatic Mock fallback for standalone testing |
| Event Bus / Tauri Listener | `assets/js/events.js` | Subscribes to typed backend events and dispatches to UI state/modules |
| Reactive Store | `assets/js/state.js` | Centralized UI state (metadata, queue, stats, playlists, library, settings, engine status) |
| Downloads (URL, Preview, Video/Audio tiles, Subtitles, Save Path, Actions) | `assets/js/modules/downloads.js` | URL inspection, format selection, subtitle options, save folder picker, `Add to queue` & `Download now`, quick settings, aggregate stats |
| Download Queue | `assets/js/modules/queue.js` | `All`/`Active`/`Done` filters, job cards, progress bars, pause/resume/cancel/retry/remove, clear completed, show in folder |
| Playlists | `assets/js/modules/playlists.js` | Playlist URL load, select all / individual checkboxes, quality selection, queue selected |
| Library | `assets/js/modules/library.js` | Completed downloads list, missing-file indicator, show in folder, refresh |
| Convert | `assets/js/modules/convert.js` | Input file picker, output format, preset, CRF slider, keep original toggle, progress & cancel |
| Settings (Network, Output Formats, System) | `assets/js/modules/settings.js` | 3-tab settings UI, bandwidth profiles & slider, 16 video + 10 audio format chips (`All`/`None`), engine health, clipboard monitor, browser integration status |

---

## 4. Rust Backend Module Structure

```text
src-tauri/
├── Cargo.toml
├── tauri.conf.json
├── capabilities/
│   └── default.json
└── src/
    ├── main.rs                 # Windows entry point
    ├── lib.rs                  # Tauri builder, plugin init, state setup, command registration
    ├── commands/               # Tauri #[tauri::command] entrypoints
    │   ├── mod.rs
    │   ├── metadata.rs         # inspect_media, get_available_formats, get_subtitles
    │   ├── downloads.rs        # download_now, add_to_queue, get_download_queue, pause/resume/cancel/retry/remove/clear
    │   ├── playlists.rs        # get_playlist_items, queue_playlist
    │   ├── library.rs          # get_library, reveal_in_folder, browse_folder, browse_file
    │   ├── settings.rs         # get_settings, update_settings, get_engine_status, set_bandwidth_limit, set_parallel_downloads
    │   └── conversion.rs       # convert_media, cancel_conversion
    ├── core/
    │   ├── mod.rs
    │   ├── models.rs           # Shared serializable DTOs & enums
    │   ├── errors.rs           # Typed FluxError enum serializable to frontend
    │   ├── events.rs           # Typed event names & emitter helpers
    │   ├── state.rs            # AppState (Arc<Mutex/RwLock>, DB, Managers, CancellationTokens)
    │   └── validation.rs       # URL validation, path sanitization, filename safety
    ├── extractor/
    │   ├── mod.rs
    │   ├── provider.rs         # ExtractorProvider async trait (keeps yt-dlp replaceable)
    │   └── ytdlp.rs            # YtDlpProvider using tokio::process::Command
    ├── downloader/
    │   ├── mod.rs
    │   ├── manager.rs          # Orchestrates job lifecycle, duplicate checks, file verification
    │   ├── queue.rs            # In-memory + SQLite-backed job queue
    │   ├── scheduler.rs        # Parallel slot scheduler + priority policy for download_now
    │   ├── progress.rs         # Parses yt-dlp progress lines into typed ProgressUpdate
    │   └── retry.rs            # Retry policy & recovery on startup
    ├── media/
    │   ├── mod.rs
    │   ├── ffmpeg.rs           # FFmpeg/FFprobe binary discovery & safe process runner
    │   ├── conversion.rs       # Conversion presets, CRF mapping, progress parsing, remux vs transcode
    │   └── subtitles.rs        # Subtitle format handling & FFmpeg conversion
    ├── network/
    │   ├── mod.rs
    │   └── bandwidth.rs        # Shared aggregate BandwidthManager
    ├── storage/
    │   ├── mod.rs
    │   ├── database.rs         # SQLite pool/connection + schema migrations
    │   ├── jobs.rs             # Download jobs CRUD & startup recovery
    │   ├── library.rs          # Completed library CRUD & file existence verification
    │   └── settings.rs         # AppSettings persistence
    └── integrations/
        ├── mod.rs
        ├── clipboard.rs        # Background clipboard URL watcher (notify-only, never auto-downloads)
        └── browser.rs          # Native messaging / WebSocket foundation (status: Not Connected)
```

---

## 5. Shared API Contract & Data Models

### Commands
- `inspect_media(url: String) -> Result<MediaMetadata, FluxError>`
- `get_available_formats(url: String) -> Result<FormatCollection, FluxError>`
- `get_subtitles(url: String) -> Result<Vec<SubtitleTrack>, FluxError>`
- `download_now(request: DownloadRequest) -> Result<DownloadJob, FluxError>`
- `add_to_queue(request: DownloadRequest) -> Result<DownloadJob, FluxError>`
- `get_download_queue() -> Result<Vec<DownloadJob>, FluxError>`
- `pause_download(job_id: String) -> Result<DownloadJob, FluxError>`
- `resume_download(job_id: String) -> Result<DownloadJob, FluxError>`
- `cancel_download(job_id: String) -> Result<DownloadJob, FluxError>`
- `retry_download(job_id: String) -> Result<DownloadJob, FluxError>`
- `remove_download(job_id: String) -> Result<(), FluxError>`
- `clear_completed_downloads() -> Result<u64, FluxError>`
- `get_playlist_items(url: String) -> Result<PlaylistMetadata, FluxError>`
- `queue_playlist(request: QueuePlaylistRequest) -> Result<Vec<DownloadJob>, FluxError>`
- `get_library() -> Result<Vec<LibraryEntry>, FluxError>`
- `reveal_in_folder(path: String) -> Result<(), FluxError>`
- `browse_folder() -> Result<Option<String>, FluxError>`
- `browse_file() -> Result<Option<String>, FluxError>`
- `convert_media(request: ConversionRequest) -> Result<String, FluxError>`
- `cancel_conversion(conversion_id: String) -> Result<(), FluxError>`
- `get_settings() -> Result<AppSettings, FluxError>`
- `update_settings(settings: AppSettings) -> Result<AppSettings, FluxError>`
- `get_engine_status() -> Result<EngineStatus, FluxError>`
- `set_bandwidth_limit(limit_kbps: Option<u64>, profile: NetworkProfile) -> Result<AppSettings, FluxError>`
- `set_parallel_downloads(count: u8) -> Result<AppSettings, FluxError>`

### Typed Events
- `metadata:started`, `metadata:completed`, `metadata:failed`
- `download:queued`, `download:started`, `download:progress`, `download:paused`, `download:resumed`, `download:processing`, `download:completed`, `download:failed`, `download:cancelled`, `download:removed`
- `queue:updated`, `playlist:loaded`
- `conversion:started`, `conversion:progress`, `conversion:completed`, `conversion:failed`
- `engine:status`, `clipboard:url-detected`

---

## 6. Key Technical Decisions

### Shared Bandwidth Management
`yt-dlp` enforces `--limit-rate` per spawned process rather than globally across processes. To enforce an **aggregate** application-wide speed limit:
- `BandwidthManager` maintains the global budget (in bytes/sec) and the count of currently active downloading jobs.
- Each job receives a dynamic share: `per_job_limit = total_budget / active_count`.
- When a new download starts or an active download finishes/pauses while an aggregate limit is set, the scheduler recalculates shares.
- **Documented Limitation**: Because `yt-dlp` reads `--limit-rate` at process startup, already-running `yt-dlp` subprocesses cannot have their `--limit-rate` mutated mid-flight without pausing/resuming (restarting with `--continue`). The `BandwidthManager` applies the exact divided budget at job start/resume and supports optional soft-rebalance on pause/resume.

### Windows-Specific Requirements
1. **No Console Flash**: All child processes (`yt-dlp`, `ffmpeg`, `ffprobe`) are spawned with Windows `CREATE_NO_WINDOW` (`0x08000000`) creation flags.
2. **Native Dialogs**: Uses `tauri-plugin-dialog` for folder and file pickers.
3. **Show in Folder**: Uses `explorer.exe /select,<normalized_path>` to highlight the exact file in Windows Explorer.
4. **App Data Directory**: Uses Tauri's `app_data_dir()` (`%LOCALAPPDATA%\com.flux.downloader\flux.db`) for SQLite storage.
5. **Startup Recovery**: Any job left in `Extracting`, `Downloading`, or `Processing` during an unexpected shutdown is automatically transitioned to `Paused` (if partial file exists) or `Queued` on startup.
6. **Least-Privilege Capabilities**: Tauri capabilities are restricted to core window, dialog, and app-defined commands.
