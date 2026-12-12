# Flux — Implementation Roadmap

## Phase 0 — Inspect and Plan
- Inspect workspace and installed toolchain (`rustc`, `cargo`, `node`, `npm`, `yt-dlp`, `ffmpeg`).
- Document architecture, module boundaries, API contract, and Windows-specific considerations.
- Deliverables: `PROJECT-ARCHITECTURE.md`, `IMPLEMENTATION-ROADMAP.md`, `PROJECT-STATUS.md`.

## Phase 1 — Frontend Only
- Build modular `frontend/` directory:
  - `index.html`
  - `assets/css/{themes,layout,components,main}.css`
  - `assets/js/{app,api,events,state,navigation}.js`
  - `assets/js/modules/{downloads,queue,playlists,library,convert,settings}.js`
- Implement Windows Fluent-inspired dark (default) and light themes, Segoe UI typography, blue/purple accent, compact desktop layout.
- Implement Mock API transport inside `api.js` so every interaction works standalone without Rust.

## Phase 2 — Rust Backend Foundation
- Initialize Tauri v2 project in `src-tauri/` (`Cargo.toml`, `tauri.conf.json`, `capabilities/default.json`).
- Implement `core/{models,errors,events,state,validation}.rs`.
- Implement `storage/{database,settings,jobs,library}.rs` with SQLite (`rusqlite` bundled).
- Implement `commands/` stubs and `get_engine_status` (real detection of Rust backend, `yt-dlp`, and `ffmpeg`).
- Verify `cargo check` / `cargo test`.

## Phase 3 — Frontend / Backend Integration
- Wire `frontend/assets/js/api.js` and `events.js` to Tauri v2 IPC (`window.__TAURI__.core.invoke` and `window.__TAURI__.event.listen`) with clean fallback when running outside Tauri.
- Connect settings persistence, queue loading, and engine status to real SQLite & backend state.
- Verify startup, shutdown, and error propagation.

## Phase 4 — Extraction and Downloads
- Implement `extractor/{provider,ytdlp}.rs` for real URL validation, metadata extraction, format listing, and subtitle tracks.
- Implement `downloader/{manager,queue,scheduler,progress,retry}.rs` for:
  - `download_now` (priority scheduling) & `add_to_queue`
  - Parallel download limit enforcement
  - Real-time progress, speed, ETA, and status events
  - Pause/resume (`--continue` + process cancellation), cancel, retry, remove, clear completed
  - Duplicate detection (URL/video ID + file hash verification)
  - Library persistence and file verification

## Phase 5 — Media and Advanced Functionality
- Implement `playlists` extraction and batch queueing (`--flat-playlist`).
- Implement subtitle downloading & FFmpeg subtitle conversion.
- Implement `media/{ffmpeg,conversion}.rs` for FFmpeg conversion/compression (CRF, presets, remux vs transcode, audio-only, keep original, progress & cancel).
- Implement `network/bandwidth.rs` aggregate bandwidth manager.
- Implement `integrations/{clipboard,browser}.rs` (clipboard URL monitor with prompt-before-add; browser integration foundation).
- Implement native Windows `browse_folder`, `browse_file`, and `reveal_in_folder`.

## Phase 6 — Windows Packaging and Testing
- Run unit tests (`cargo test`) across core, validation, storage, bandwidth, and conversion modules.
- Test Tauri build (`cargo build --release` / `tauri build`) and verify Windows bundle/installer generation.
- Update `PROJECT-STATUS.md` with final verification results.
