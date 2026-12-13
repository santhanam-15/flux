export const VIDEO_OUTPUT_TARGETS = [
  'MP4', 'MKV', 'WebM', 'MOV', 'AVI', 'FLV', 'WMV', 'MPEG',
  'GIF', '3GP', 'M4V', 'TS', 'OGV', 'VOB', 'ASF', 'NUT'
];

export const AUDIO_OUTPUT_TARGETS = [
  'MP3', 'M4A / AAC', 'FLAC', 'WAV', 'Opus',
  'Ogg Vorbis', 'AIFF', 'ALAC', 'WMA', 'AC-3'
];

export const state = {
  activeNav: 'downloads',
  theme: 'dark',
  mediaMode: 'video', // 'video' | 'audio'
  inspectedMedia: null,
  selectedFormatExt: null,
  selectedFormatId: null,
  selectedFormats: {
    video: { ext: null, id: null },
    audio: { ext: null, id: null },
  },
  isOnline: typeof navigator !== 'undefined' ? navigator.onLine : true,
  offlineWaitingCount: 0,
  downloadsPlaylist: null,
  downloadsPlaylistSelectedIds: new Set(),
  queueFilter: 'active', // 'active' | 'completed' | 'cancelled_failed'
  queue: [],
  playlist: null,
  playlistSelectedIds: new Set(),
  library: [],
  activeConversionId: null,
  engineStatus: {
    rust_backend: { available: false, version: null, message: 'Checking...' },
    yt_dlp: { available: false, version: null, message: 'Checking...' },
    ffmpeg: { available: false, version: null, message: 'Checking...' },
    browser_extension_connected: false,
  },
  settings: {
    theme: 'dark',
    default_save_path: '',
    subtitles_enabled: false,
    subtitle_mode: 'off',
    subtitle_language: 'en',
    subtitle_type: 'both',
    parallel_downloads: 2,
    duplicate_warning: true,
    network_profile: 'unlimited',
    bandwidth_limit_kbps: null,
    clipboard_monitoring: false,
    enabled_video_formats: [...VIDEO_OUTPUT_TARGETS],
    enabled_audio_formats: [...AUDIO_OUTPUT_TARGETS],
    library_history_limit: 100,
  },
};

const listeners = new Map();

export function subscribe(key, fn) {
  if (!listeners.has(key)) listeners.set(key, new Set());
  listeners.get(key).add(fn);
  return () => listeners.get(key)?.delete(fn);
}

export function emitState(key) {
  listeners.get(key)?.forEach((fn) => fn(state));
}

export function formatBytes(bytes) {
  if (bytes == null || Number.isNaN(bytes) || bytes <= 0) return 'Unknown size';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let idx = 0;
  let val = Number(bytes);
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024;
    idx += 1;
  }
  return `${val.toFixed(idx === 0 ? 0 : 1)} ${units[idx]}`;
}

export function formatSpeed(bytesPerSec) {
  if (!bytesPerSec || bytesPerSec <= 0) return '0 B/s';
  return `${formatBytes(bytesPerSec)}/s`;
}

export function formatDuration(seconds) {
  if (seconds == null || Number.isNaN(seconds)) return '--:--';
  const s = Math.max(0, Math.floor(seconds));
  const hrs = Math.floor(s / 3600);
  const mins = Math.floor((s % 3600) / 60);
  const secs = s % 60;
  if (hrs > 0) {
    return `${hrs}:${String(mins).padStart(2, '0')}:${String(secs).padStart(2, '0')}`;
  }
  return `${mins}:${String(secs).padStart(2, '0')}`;
}
