import { dispatchMockEvent } from './events.js';
import { AUDIO_OUTPUT_TARGETS, VIDEO_OUTPUT_TARGETS } from './state.js';

function isTauriAvailable() {
  return Boolean(window.__TAURI__?.core?.invoke);
}

async function invokeTauri(cmd, args = {}) {
  return window.__TAURI__.core.invoke(cmd, args);
}

// Standalone Mock Transport (used only when running frontend outside Tauri)
const mockStore = {
  settings: {
    theme: 'dark',
    default_save_path: 'C:\\Users\\Public\\Downloads\\Flux',
    subtitles_enabled: false,
    subtitle_language: 'en',
    subtitle_type: 'both',
    parallel_downloads: 2,
    duplicate_warning: true,
    network_profile: 'unlimited',
    bandwidth_limit_kbps: null,
    clipboard_monitoring: false,
    enabled_video_formats: [...VIDEO_OUTPUT_TARGETS],
    enabled_audio_formats: [...AUDIO_OUTPUT_TARGETS],
  },
  queue: [],
  library: [],
  timers: new Map(),
};

function mockRunJob(jobId) {
  const job = mockStore.queue.find((j) => j.id === jobId);
  if (!job) return;
  job.status = 'Downloading';
  dispatchMockEvent('download:started', { ...job });

  const timer = setInterval(() => {
    const current = mockStore.queue.find((j) => j.id === jobId);
    if (!current || current.status !== 'Downloading') {
      clearInterval(timer);
      mockStore.timers.delete(jobId);
      return;
    }
    current.progress = Math.min(100, current.progress + 20);
    current.speed_bytes_per_sec = 4_200_000;
    dispatchMockEvent('download:progress', { ...current });

    if (current.progress >= 100) {
      clearInterval(timer);
      mockStore.timers.delete(jobId);
      current.status = 'Completed';
      current.speed_bytes_per_sec = 0;
      current.output_path = `${current.save_path}\\${current.title}.${current.format_ext}`;
      mockStore.library.unshift({
        id: current.id,
        title: current.title,
        format: current.format_ext.toUpperCase(),
        file_size: current.estimated_size || 12_500_000,
        file_path: current.output_path,
        exists: true,
        completed_at: new Date().toISOString(),
      });
      dispatchMockEvent('download:completed', { ...current });
    }
  }, 450);

  mockStore.timers.set(jobId, timer);
}

const mockHandlers = {
  async inspect_media({ url }) {
    if (!/^https?:\/\//i.test(url)) {
      throw { code: 'INVALID_URL', message: 'Please enter a valid http(s) URL.' };
    }
    return {
      url,
      media_id: 'mock-id-001',
      title: 'Sample Media Preview (Mock Mode)',
      uploader: 'Flux Mock Extractor',
      duration_seconds: 252,
      thumbnail_url: null,
      video_formats: [
        { format_id: '137+140', quality_label: '1080p', ext: 'mp4', fps: 60, estimated_size: 145_000_000, is_best: true },
        { format_id: '136+140', quality_label: '720p', ext: 'mp4', fps: 30, estimated_size: 72_000_000, is_best: false },
        { format_id: '248+251', quality_label: '1080p', ext: 'webm', fps: 60, estimated_size: 118_000_000, is_best: false },
      ],
      audio_formats: [
        { format_id: '251', quality_label: '160 kbps', ext: 'opus', estimated_size: 5_100_000, is_best: true },
        { format_id: '140', quality_label: '128 kbps', ext: 'm4a', estimated_size: 4_100_000, is_best: false },
      ],
      subtitles: [
        { code: 'en', name: 'English', is_auto: false },
        { code: 'ta', name: 'Tamil', is_auto: true },
      ],
    };
  },
  async add_to_queue({ request }) {
    const job = {
      id: `job-${Date.now()}`,
      url: request.url,
      title: request.title || 'Untitled Media',
      quality_label: request.quality_label,
      format_ext: request.format_ext,
      estimated_size: request.estimated_size || null,
      subtitles_enabled: request.subtitles_enabled,
      save_path: request.save_path,
      output_path: null,
      status: 'Queued',
      progress: 0,
      speed_bytes_per_sec: 0,
      error_message: null,
    };
    mockStore.queue.unshift(job);
    dispatchMockEvent('download:queued', { ...job });
    return job;
  },
  async download_now({ request }) {
    const job = await mockHandlers.add_to_queue({ request });
    setTimeout(() => mockRunJob(job.id), 150);
    return job;
  },
  async get_download_queue() {
    return [...mockStore.queue];
  },
  async pause_download({ jobId }) {
    const job = mockStore.queue.find((j) => j.id === jobId);
    if (job) {
      job.status = 'Paused';
      job.speed_bytes_per_sec = 0;
      dispatchMockEvent('download:paused', { ...job });
    }
    return job;
  },
  async resume_download({ jobId }) {
    const job = mockStore.queue.find((j) => j.id === jobId);
    if (job) mockRunJob(jobId);
    return job;
  },
  async cancel_download({ jobId }) {
    const job = mockStore.queue.find((j) => j.id === jobId);
    if (job) {
      job.status = 'Cancelled';
      job.speed_bytes_per_sec = 0;
      dispatchMockEvent('download:cancelled', { ...job });
    }
    return job;
  },
  async retry_download({ jobId }) {
    const job = mockStore.queue.find((j) => j.id === jobId);
    if (job) {
      job.progress = 0;
      mockRunJob(jobId);
    }
    return job;
  },
  async remove_download({ jobId }) {
    mockStore.queue = mockStore.queue.filter((j) => j.id !== jobId);
    dispatchMockEvent('download:removed', { id: jobId });
  },
  async clear_completed_downloads() {
    const before = mockStore.queue.length;
    mockStore.queue = mockStore.queue.filter((j) => !['Completed', 'Cancelled'].includes(j.status));
    return before - mockStore.queue.length;
  },
  async get_playlist_items({ url }) {
    if (!/^https?:\/\//i.test(url)) {
      throw { code: 'INVALID_URL', message: 'Invalid playlist URL.' };
    }
    return {
      title: 'Mock Playlist',
      items: [
        { id: 'pl-1', url: `${url}&index=1`, title: 'Mock Track 1', duration_seconds: 185, available: true },
        { id: 'pl-2', url: `${url}&index=2`, title: 'Mock Track 2', duration_seconds: 240, available: true },
      ],
    };
  },
  async queue_playlist({ request }) {
    const created = [];
    for (const item of request.items) {
      const job = await mockHandlers.add_to_queue({
        request: {
          url: item.url,
          title: item.title,
          quality_label: request.quality_preset,
          format_ext: request.quality_preset === 'audio' ? 'm4a' : 'mp4',
          estimated_size: null,
          subtitles_enabled: false,
          save_path: mockStore.settings.default_save_path,
        },
      });
      created.push(job);
    }
    return created;
  },
  async get_library() {
    return [...mockStore.library];
  },
  async clear_library() {
    const count = mockStore.library.length;
    mockStore.library = [];
    return count;
  },
  async reveal_in_folder() {},
  async browse_folder() {
    return mockStore.settings.default_save_path;
  },
  async browse_file() {
    return 'C:\\Users\\Public\\Videos\\sample.mp4';
  },
  async convert_media() {
    const id = `conv-${Date.now()}`;
    dispatchMockEvent('conversion:started', { id });
    let pct = 0;
    const t = setInterval(() => {
      pct += 25;
      dispatchMockEvent('conversion:progress', { id, percent: pct });
      if (pct >= 100) {
        clearInterval(t);
        dispatchMockEvent('conversion:completed', { id, output_path: 'C:\\Users\\Public\\Videos\\sample_converted.mp4' });
      }
    }, 350);
    return id;
  },
  async cancel_conversion() {},
  async get_settings() {
    return { ...mockStore.settings };
  },
  async update_settings({ settings }) {
    mockStore.settings = { ...mockStore.settings, ...settings };
    return { ...mockStore.settings };
  },
  async get_engine_status() {
    return {
      rust_backend: { available: false, version: null, message: 'Mock UI Mode' },
      yt_dlp: { available: false, version: null, message: 'Mock UI Mode' },
      ffmpeg: { available: false, version: null, message: 'Mock UI Mode' },
      browser_extension_connected: false,
    };
  },
  async set_bandwidth_limit({ limitKbps, profile }) {
    mockStore.settings.bandwidth_limit_kbps = limitKbps;
    mockStore.settings.network_profile = profile;
    return { ...mockStore.settings };
  },
  async set_parallel_downloads({ count }) {
    mockStore.settings.parallel_downloads = count;
    return { ...mockStore.settings };
  },
};

async function call(command, args = {}) {
  if (isTauriAvailable()) {
    try {
      return await invokeTauri(command, args);
    } catch (err) {
      if (typeof err === 'string') {
        throw new Error(err);
      }
      if (err && typeof err === 'object') {
        const msg = err.details || err.message || err.code || JSON.stringify(err);
        const wrapped = new Error(msg);
        wrapped.code = err.code;
        throw wrapped;
      }
      throw new Error('Unknown backend error');
    }
  }
  const handler = mockHandlers[command];
  if (!handler) {
    throw new Error(`No mock handler for command: ${command}`);
  }
  return handler(args);
}

export const api = {
  inspectMedia: (url) => call('inspect_media', { url }),
  getAvailableFormats: (url) => call('get_available_formats', { url }),
  getSubtitles: (url) => call('get_subtitles', { url }),
  downloadNow: (request) => call('download_now', { request }),
  addToQueue: (request) => call('add_to_queue', { request }),
  getDownloadQueue: () => call('get_download_queue'),
  pauseDownload: (jobId) => call('pause_download', { jobId }),
  resumeDownload: (jobId) => call('resume_download', { jobId }),
  cancelDownload: (jobId) => call('cancel_download', { jobId }),
  retryDownload: (jobId) => call('retry_download', { jobId }),
  removeDownload: (jobId) => call('remove_download', { jobId }),
  clearCompletedDownloads: () => call('clear_completed_downloads'),
  startAllDownloads: () => call('start_all_downloads'),
  pauseAllDownloads: () => call('pause_all_downloads'),
  getPlaylistItems: (url) => call('get_playlist_items', { url }),
  queuePlaylist: (request) => call('queue_playlist', { request }),
  getFreeDiskSpace: (path) => call('get_free_disk_space', { path }),
  fetchVideoFormatsLazy: (url, videoId) => call('fetch_video_formats_lazy', { url, videoId }),
  getLibrary: () => call('get_library'),
  clearLibrary: () => call('clear_library'),
  revealInFolder: (path) => call('reveal_in_folder', { path }),
  browseFolder: () => call('browse_folder'),
  browseFile: () => call('browse_file'),
  convertMedia: (request) => call('convert_media', { request }),
  cancelConversion: (conversionId) => call('cancel_conversion', { conversionId }),
  getSettings: () => call('get_settings'),
  updateSettings: (settings) => call('update_settings', { settings }),
  getEngineStatus: () => call('get_engine_status'),
  setBandwidthLimit: (limitKbps, profile) => call('set_bandwidth_limit', { limitKbps, profile }),
  setParallelDownloads: (count) => call('set_parallel_downloads', { count }),
};
