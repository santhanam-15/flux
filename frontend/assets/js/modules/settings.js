import { api } from '../api.js';
import { onBackendEvent } from '../events.js';
import {
  AUDIO_OUTPUT_TARGETS,
  VIDEO_OUTPUT_TARGETS,
  emitState,
  state,
  subscribe,
} from '../state.js';

export function initSettingsModule({ showToast }) {
  const profileSelect = document.getElementById('network-profile-select');
  const speedSlider = document.getElementById('network-speed-slider');
  const speedValueEl = document.getElementById('network-speed-value');

  const videoGrid = document.getElementById('video-formats-grid');
  const audioGrid = document.getElementById('audio-formats-grid');
  const videoCountEl = document.getElementById('video-format-count');
  const audioCountEl = document.getElementById('audio-format-count');
  const videoAllBtn = document.getElementById('video-formats-all-btn');
  const videoNoneBtn = document.getElementById('video-formats-none-btn');
  const audioAllBtn = document.getElementById('audio-formats-all-btn');
  const audioNoneBtn = document.getElementById('audio-formats-none-btn');

  const rustStatusEl = document.getElementById('engine-rust-status');
  const ytdlpStatusEl = document.getElementById('engine-ytdlp-status');
  const ffmpegStatusEl = document.getElementById('engine-ffmpeg-status');
  const recheckBtn = document.getElementById('recheck-engines-btn');
  const clipboardToggle = document.getElementById('clipboard-monitor-toggle');
  const libraryLimitInput = document.getElementById('library-history-limit-input');
  const browserExtEl = document.getElementById('browser-ext-status');
  const sidebarPill = document.getElementById('sidebar-engine-pill');
  const sidebarText = document.getElementById('sidebar-engine-text');

  // Settings tabs
  document.querySelectorAll('[data-settings-tab]').forEach((btn) => {
    btn.addEventListener('click', () => {
      const target = btn.dataset.settingsTab;
      document.querySelectorAll('[data-settings-tab]').forEach((b) =>
        b.classList.toggle('active', b.dataset.settingsTab === target)
      );
      document.querySelectorAll('.settings-panel').forEach((panel) => {
        panel.classList.toggle('hidden', panel.id !== `settings-tab-${target}`);
      });
    });
  });

  function renderNetworkTab() {
    const prof = state.settings.network_profile || 'unlimited';
    profileSelect.value = prof;
    const mbps = state.settings.bandwidth_limit_kbps
      ? state.settings.bandwidth_limit_kbps / 1024
      : 5;
    speedSlider.value = String(Math.max(0.25, Math.min(50, mbps)));
    speedSlider.disabled = prof === 'unlimited';
    speedValueEl.textContent =
      prof === 'unlimited' ? 'Unlimited' : `${Number(speedSlider.value).toFixed(2)} MB/s`;
  }

  async function applyBandwidth(profile, mbpsValue) {
    let limitKbps = null;
    if (profile === 'balanced') limitKbps = 5 * 1024;
    else if (profile === 'background') limitKbps = Math.round(0.5 * 1024);
    else if (profile === 'custom') limitKbps = Math.round(Number(mbpsValue) * 1024);

    try {
      state.settings = await api.setBandwidthLimit(limitKbps, profile);
      emitState('settings');
      renderNetworkTab();
    } catch (err) {
      showToast(err?.message || 'Failed to update bandwidth limit.', 'error');
    }
  }

  profileSelect.addEventListener('change', () => {
    applyBandwidth(profileSelect.value, speedSlider.value);
  });

  speedSlider.addEventListener('input', () => {
    profileSelect.value = 'custom';
    speedValueEl.textContent = `${Number(speedSlider.value).toFixed(2)} MB/s`;
  });
  speedSlider.addEventListener('change', () => {
    applyBandwidth('custom', speedSlider.value);
  });

  function renderFormatChips() {
    const enabledVideo = new Set(state.settings.enabled_video_formats || []);
    const enabledAudio = new Set(state.settings.enabled_audio_formats || []);

    videoCountEl.textContent = String(enabledVideo.size);
    audioCountEl.textContent = String(enabledAudio.size);

    videoGrid.innerHTML = '';
    for (const fmt of VIDEO_OUTPUT_TARGETS) {
      const chip = document.createElement('button');
      chip.type = 'button';
      chip.className = `format-chip ${enabledVideo.has(fmt) ? 'active' : ''}`;
      chip.textContent = fmt;
      chip.addEventListener('click', async () => {
        if (enabledVideo.has(fmt)) enabledVideo.delete(fmt);
        else enabledVideo.add(fmt);
        state.settings.enabled_video_formats = [...enabledVideo];
        await saveSettings();
        renderFormatChips();
      });
      videoGrid.appendChild(chip);
    }

    audioGrid.innerHTML = '';
    for (const fmt of AUDIO_OUTPUT_TARGETS) {
      const chip = document.createElement('button');
      chip.type = 'button';
      chip.className = `format-chip ${enabledAudio.has(fmt) ? 'active' : ''}`;
      chip.textContent = fmt;
      chip.addEventListener('click', async () => {
        if (enabledAudio.has(fmt)) enabledAudio.delete(fmt);
        else enabledAudio.add(fmt);
        state.settings.enabled_audio_formats = [...enabledAudio];
        await saveSettings();
        renderFormatChips();
      });
      audioGrid.appendChild(chip);
    }
  }

  async function saveSettings() {
    try {
      state.settings = await api.updateSettings(state.settings);
      emitState('settings');
    } catch (err) {
      showToast(err?.message || 'Failed to save settings.', 'error');
    }
  }

  videoAllBtn.addEventListener('click', async () => {
    state.settings.enabled_video_formats = [...VIDEO_OUTPUT_TARGETS];
    await saveSettings();
    renderFormatChips();
  });
  videoNoneBtn.addEventListener('click', async () => {
    state.settings.enabled_video_formats = [];
    await saveSettings();
    renderFormatChips();
  });
  audioAllBtn.addEventListener('click', async () => {
    state.settings.enabled_audio_formats = [...AUDIO_OUTPUT_TARGETS];
    await saveSettings();
    renderFormatChips();
  });
  audioNoneBtn.addEventListener('click', async () => {
    state.settings.enabled_audio_formats = [];
    await saveSettings();
    renderFormatChips();
  });

  function applyEnginePill(el, info) {
    if (!info) return;
    el.className = `pill ${info.available ? 'pill-success' : 'pill-warning'}`;
    el.textContent = info.available
      ? `Connected${info.version ? ` (${info.version})` : ''}`
      : info.message || 'Not found';
  }

  function renderEngineStatus() {
    const st = state.engineStatus;
    applyEnginePill(rustStatusEl, st.rust_backend);
    applyEnginePill(ytdlpStatusEl, st.yt_dlp);
    applyEnginePill(ffmpegStatusEl, st.ffmpeg);

    clipboardToggle.checked = Boolean(state.settings.clipboard_monitoring);
    browserExtEl.className = `pill ${st.browser_extension_connected ? 'pill-success' : ''}`;
    browserExtEl.textContent = st.browser_extension_connected ? 'Connected' : 'Not connected';

    const allOk = st.rust_backend?.available && st.yt_dlp?.available && st.ffmpeg?.available;
    sidebarPill.className = `pill ${allOk ? 'pill-success' : 'pill-warning'}`;
    sidebarText.textContent = allOk
      ? 'Engines ready'
      : st.rust_backend?.available
        ? 'Partial engines'
        : 'Mock UI Mode';
  }

  async function refreshEngineStatus() {
    try {
      state.engineStatus = await api.getEngineStatus();
      renderEngineStatus();
    } catch (err) {
      showToast(err?.message || 'Engine health check failed.', 'error');
    }
  }

  recheckBtn.addEventListener('click', refreshEngineStatus);
  clipboardToggle.addEventListener('change', async () => {
    state.settings.clipboard_monitoring = clipboardToggle.checked;
    await saveSettings();
  });

  if (libraryLimitInput) {
    libraryLimitInput.addEventListener('change', async () => {
      const val = Math.max(10, Math.min(1000, Math.round(Number(libraryLimitInput.value) || 100)));
      libraryLimitInput.value = String(val);
      state.settings.library_history_limit = val;
      await saveSettings();
    });
  }

  onBackendEvent('engine:status', (payload) => {
    state.engineStatus = payload;
    renderEngineStatus();
  });

  subscribe('settings', () => {
    renderNetworkTab();
    renderFormatChips();
    clipboardToggle.checked = Boolean(state.settings.clipboard_monitoring);
    if (libraryLimitInput) {
      libraryLimitInput.value = String(state.settings.library_history_limit ?? 100);
    }
  });

  renderNetworkTab();
  renderFormatChips();
  renderEngineStatus();

  return { refreshEngineStatus };
}
