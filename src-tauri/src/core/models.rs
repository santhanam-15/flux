use serde::{Deserialize, Serialize};

pub const VIDEO_OUTPUT_TARGETS: &[&str] = &[
    "MP4", "MKV", "WebM", "MOV", "AVI", "FLV", "WMV", "MPEG",
    "GIF", "3GP", "M4V", "TS", "OGV", "VOB", "ASF", "NUT",
];

pub const AUDIO_OUTPUT_TARGETS: &[&str] = &[
    "MP3", "M4A / AAC", "FLAC", "WAV", "Opus",
    "Ogg Vorbis", "AIFF", "ALAC", "WMA", "AC-3",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoFormat {
    pub format_id: String,
    pub quality_label: String,
    pub ext: String,
    pub estimated_size: Option<u64>,
    pub is_best: bool,
    pub height: Option<u32>,
    #[serde(default)]
    pub fps: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioFormat {
    pub format_id: String,
    pub quality_label: String,
    pub ext: String,
    pub estimated_size: Option<u64>,
    pub is_best: bool,
    pub abr: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubtitleTrack {
    pub code: String,
    pub name: String,
    pub is_auto: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FormatCollection {
    pub video_formats: Vec<VideoFormat>,
    pub audio_formats: Vec<AudioFormat>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaMetadata {
    pub url: String,
    pub media_id: Option<String>,
    pub title: String,
    pub uploader: Option<String>,
    pub duration_seconds: Option<u64>,
    pub thumbnail_url: Option<String>,
    pub video_formats: Vec<VideoFormat>,
    pub audio_formats: Vec<AudioFormat>,
    pub subtitles: Vec<SubtitleTrack>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum JobStatus {
    Queued,
    Extracting,
    Downloading,
    Paused,
    WaitingForNetwork,
    Retrying,
    NeedsAttention,
    Processing,
    Completed,
    Failed,
    Cancelled,
}

impl JobStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Queued => "Queued",
            Self::Extracting => "Extracting",
            Self::Downloading => "Downloading",
            Self::Paused => "Paused",
            Self::WaitingForNetwork => "WaitingForNetwork",
            Self::Retrying => "Retrying",
            Self::NeedsAttention => "NeedsAttention",
            Self::Processing => "Processing",
            Self::Completed => "Completed",
            Self::Failed => "Failed",
            Self::Cancelled => "Cancelled",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s {
            "Extracting" => Self::Extracting,
            "Downloading" => Self::Downloading,
            "Paused" => Self::Paused,
            "WaitingForNetwork" => Self::WaitingForNetwork,
            "Retrying" => Self::Retrying,
            "NeedsAttention" => Self::NeedsAttention,
            "Processing" => Self::Processing,
            "Completed" => Self::Completed,
            "Failed" => Self::Failed,
            "Cancelled" => Self::Cancelled,
            _ => Self::Queued,
        }
    }
}

fn default_subtitle_mode() -> String {
    "off".to_string()
}

fn default_max_attempts() -> u32 {
    6
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadRequest {
    pub url: String,
    pub media_id: Option<String>,
    pub title: String,
    pub media_mode: String,
    pub format_id: String,
    pub quality_label: String,
    pub format_ext: String,
    pub estimated_size: Option<u64>,
    pub subtitles_enabled: bool,
    #[serde(default = "default_subtitle_mode")]
    pub subtitle_mode: String,
    pub subtitle_language: String,
    pub subtitle_type: String,
    pub save_path: String,
    #[serde(default)]
    pub playlist_id: Option<String>,
    #[serde(default)]
    pub playlist_title: Option<String>,
    #[serde(default)]
    pub thumbnail_url: Option<String>,
    #[serde(default)]
    pub audio_format_id: Option<String>,
    #[serde(default)]
    pub audio_label: Option<String>,
    #[serde(default)]
    pub ceiling_height: Option<u32>,
    #[serde(default)]
    pub container: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadJob {
    pub id: String,
    pub url: String,
    pub media_id: Option<String>,
    pub title: String,
    pub media_mode: String,
    pub format_id: String,
    pub quality_label: String,
    pub format_ext: String,
    pub estimated_size: Option<u64>,
    pub subtitles_enabled: bool,
    #[serde(default = "default_subtitle_mode")]
    pub subtitle_mode: String,
    pub subtitle_language: String,
    pub subtitle_type: String,
    pub save_path: String,
    pub output_path: Option<String>,
    pub file_hash: Option<String>,
    pub status: JobStatus,
    pub progress: f64,
    pub speed_bytes_per_sec: u64,
    pub priority: i32,
    pub error_message: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub playlist_id: Option<String>,
    #[serde(default)]
    pub playlist_title: Option<String>,
    #[serde(default)]
    pub thumbnail_url: Option<String>,
    #[serde(default)]
    pub status_detail: Option<String>,
    #[serde(default)]
    pub attempt: u32,
    #[serde(default = "default_max_attempts")]
    pub max_attempts: u32,
    #[serde(default)]
    pub retry_in_secs: Option<u64>,
    #[serde(default)]
    pub audio_format_id: Option<String>,
    #[serde(default)]
    pub audio_label: Option<String>,
    #[serde(default)]
    pub ceiling_height: Option<u32>,
    #[serde(default)]
    pub container: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaylistItem {
    pub id: String,
    pub url: String,
    pub title: String,
    pub duration_seconds: Option<u64>,
    pub available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaylistMetadata {
    pub title: String,
    pub items: Vec<PlaylistItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueuePlaylistRequest {
    pub items: Vec<PlaylistItem>,
    pub quality_preset: String,
    pub save_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryEntry {
    pub id: String,
    pub title: String,
    pub format: String,
    pub file_size: u64,
    pub file_path: String,
    pub file_hash: Option<String>,
    pub exists: bool,
    pub completed_at: String,
    #[serde(default)]
    pub thumbnail_url: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub format_id: Option<String>,
    #[serde(default)]
    pub quality_label: Option<String>,
    #[serde(default)]
    pub format_ext: Option<String>,
    #[serde(default)]
    pub save_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversionRequest {
    pub input_path: String,
    pub output_format: String,
    #[serde(default)]
    pub preset: String,
    #[serde(default)]
    pub crf: u8,
    pub keep_original: bool,
    #[serde(default)]
    pub use_gpu: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NetworkProfile {
    Unlimited,
    Balanced,
    Background,
    Custom,
}

impl Default for NetworkProfile {
    fn default() -> Self {
        Self::Unlimited
    }
}

fn default_library_limit() -> u32 {
    100
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub theme: String,
    pub default_save_path: String,
    pub subtitles_enabled: bool,
    #[serde(default = "default_subtitle_mode")]
    pub subtitle_mode: String,
    pub subtitle_language: String,
    pub subtitle_type: String,
    pub parallel_downloads: u8,
    pub duplicate_warning: bool,
    pub network_profile: NetworkProfile,
    pub bandwidth_limit_kbps: Option<u64>,
    pub clipboard_monitoring: bool,
    pub enabled_video_formats: Vec<String>,
    pub enabled_audio_formats: Vec<String>,
    #[serde(default = "default_library_limit")]
    pub library_history_limit: u32,
}

impl Default for AppSettings {
    fn default() -> Self {
        let default_downloads = std::env::var("USERPROFILE")
            .map(|p| format!(r"{}\Downloads\Flux", p))
            .unwrap_or_else(|_| r"C:\Users\Public\Downloads\Flux".to_string());

        Self {
            theme: "dark".to_string(),
            default_save_path: default_downloads,
            subtitles_enabled: false,
            subtitle_mode: "off".to_string(),
            subtitle_language: "en".to_string(),
            subtitle_type: "both".to_string(),
            parallel_downloads: 2,
            duplicate_warning: true,
            network_profile: NetworkProfile::Unlimited,
            bandwidth_limit_kbps: None,
            clipboard_monitoring: false,
            enabled_video_formats: VIDEO_OUTPUT_TARGETS.iter().map(|s| s.to_string()).collect(),
            enabled_audio_formats: AUDIO_OUTPUT_TARGETS.iter().map(|s| s.to_string()).collect(),
            library_history_limit: 100,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineInfo {
    pub available: bool,
    pub version: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineStatus {
    pub rust_backend: EngineInfo,
    pub yt_dlp: EngineInfo,
    pub ffmpeg: EngineInfo,
    pub browser_extension_connected: bool,
}
