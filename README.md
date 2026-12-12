# Flux — Windows Desktop Media Downloader

A modular Windows desktop media downloader and converter built with **Tauri v2**, **Rust**, **Tokio**, **SQLite**, **yt-dlp**, and **FFmpeg**.

## Project Structure

- `frontend/` — Standalone modular HTML/CSS/ES-Module UI with a single IPC abstraction (`assets/js/api.js`) and automatic Mock API fallback for browser-only UI testing.
- `src-tauri/` — Rust backend organized into independent modules:
  - `commands/` — Thin Tauri command handlers
  - `core/` — Shared DTOs, `FluxError`, `AppState`, validation, and typed events
  - `extractor/` — `ExtractorProvider` trait + `YtDlpProvider`
  - `downloader/` — Queue, parallel scheduler, progress parser, SHA-256 verification
  - `media/` — FFmpeg locator, transcoding/remuxing, subtitle handling
  - `network/` — Shared aggregate `BandwidthManager`
  - `storage/` — Bundled SQLite persistence & startup recovery
  - `integrations/` — Clipboard URL monitor & browser extension foundation

## Prerequisites

- **Rust** (`stable-x86_64-pc-windows-gnu` configured via `rustup override` for MinGW `gcc.exe` / `windres`)
- **Node.js & npm** (for `@tauri-apps/cli`)
- **yt-dlp** on `PATH` (or beside `flux.exe`)
- **FFmpeg** on `PATH`, beside `flux.exe`, or at `D:\I FILES\projects\yd\ffmpeg.exe`

## Development & Build

Run Rust unit tests:
```powershell
cd src-tauri
cargo test
```

Run in desktop dev mode:
```powershell
npx tauri dev
```

Build release executable & Windows NSIS installer:
```powershell
npx tauri build --bundles nsis
```

Outputs are generated in `D:\flux-target\release\flux.exe` and `D:\flux-target\release\bundle\nsis\Flux_0.1.0_x64-setup.exe`.
