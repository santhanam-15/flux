import { api } from '../api.js';
import { onBackendEvent } from '../events.js';
import { formatBytes, formatDuration, formatSpeed, state, subscribe } from '../state.js';
import { navigateTo } from '../navigation.js';

export function initDownloadsModule({ showToast }) {
  const urlInput = document.getElementById('media-url-input');
  const pasteBtn = document.getElementById('paste-url-btn');
  const inspectBtn = document.getElementById('inspect-url-btn');
  const dropZone = document.getElementById('url-drop-zone');

  const thumbBox = document.getElementById('media-thumb-box');
  const titleEl = document.getElementById('media-title');
  const metaSubEl = document.getElementById('media-meta-sub');
  const tilesContainer = document.getElementById('quality-tiles-container');

  const subModeSelect = document.getElementById('subtitle-mode-select');
  const subLangSelect = document.getElementById('subtitle-lang-select');
  const subTypeSelect = document.getElementById('subtitle-type-select');
  const subNote = document.getElementById('subtitle-availability-note');

  const savePathInput = document.getElementById('save-path-input');
  const browseFolderBtn = document.getElementById('browse-folder-btn');
  const addToQueueBtn = document.getElementById('add-to-queue-btn');
  const downloadNowBtn = document.getElementById('download-now-btn');

  const statSpeed = document.getElementById('stat-total-speed');
  const statActive = document.getElementById('stat-active-count');
  const statCompleted = document.getElementById('stat-completed-count');
  const quickSpeedLabel = document.getElementById('quick-speed-limit-label');
  const quickChangeSpeedBtn = document.getElementById('quick-change-speed-btn');
  const quickParallelSelect = document.getElementById('quick-parallel-select');
  const quickDuplicateToggle = document.getElementById('quick-duplicate-toggle');

  function renderQualityTiles() {
    const media = state.inspectedMedia;
    if (!media) {
      tilesContainer.innerHTML = `<div class="empty-state" style="grid-column:1/-1;padding:14px;">Inspect a media link to load available formats.</div>`;
      addToQueueBtn.disabled = true;
      downloadNowBtn.disabled = true;
      return;
    }

    const formats = state.mediaMode === 'video' ? media.video_formats : media.audio_formats;
    if (!formats || formats.length === 0) {
      tilesContainer.innerHTML = `<div class="empty-state" style="grid-column:1/-1;padding:14px;">No ${state.mediaMode} formats available for this media.</div>`;
      state.selectedFormatId = null;
      addToQueueBtn.disabled = true;
      downloadNowBtn.disabled = true;
      return;
    }

    if (!formats.some((f) => f.format_id === state.selectedFormatId)) {
      const best = formats.find((f) => f.is_best) || formats[0];
      state.selectedFormatId = best.format_id;
    }

    tilesContainer.innerHTML = '';
    for (const fmt of formats) {
      const tile = document.createElement('button');
      tile.type = 'button';
      tile.className = `quality-tile ${fmt.format_id === state.selectedFormatId ? 'selected' : ''}`;
      const sizeText = fmt.estimated_size ? formatBytes(fmt.estimated_size) : 'Size unknown';
      tile.innerHTML = `
        ${fmt.is_best ? '<span class="quality-best-badge">Best</span>' : ''}
        <span class="quality-tile-label">${escapeHtml(fmt.quality_label)}</span>
        <span class="quality-tile-sub">${escapeHtml(fmt.ext.toUpperCase())} · ${escapeHtml(sizeText)}</span>
      `;
      tile.addEventListener('click', () => {
        state.selectedFormatId = fmt.format_id;
        renderQualityTiles();
      });
      tilesContainer.appendChild(tile);
    }

    addToQueueBtn.disabled = false;
    downloadNowBtn.disabled = false;
  }

  function renderMediaPreview(media) {
    if (!media) {
      thumbBox.innerHTML = '<span>No media</span>';
      titleEl.textContent = 'Enter a URL and click Inspect link';
      metaSubEl.innerHTML = '<span>Source metadata will appear here</span>';
      return;
    }

    if (media.thumbnail_url) {
      thumbBox.innerHTML = `<img src="${escapeHtml(media.thumbnail_url)}" alt="Thumbnail" />`;
    } else {
      thumbBox.innerHTML = '<span>No thumbnail</span>';
    }

    titleEl.textContent = media.title;
    const parts = [];
    if (media.uploader) parts.push(`<span>${escapeHtml(media.uploader)}</span>`);
    if (media.duration_seconds != null) parts.push(`<span>Duration: ${formatDuration(media.duration_seconds)}</span>`);
    metaSubEl.innerHTML = parts.join('') || '<span>Metadata loaded</span>';

    // Populate subtitle languages
    const baseOptions = [
      { value: 'all', label: 'All languages' },
      { value: 'en', label: 'English' },
      { value: 'ta', label: 'Tamil' },
      { value: 'hi', label: 'Hindi' },
    ];
    const seen = new Set(baseOptions.map((o) => o.value));
    const subs = media.subtitles || [];
    for (const s of subs) {
      if (!seen.has(s.code)) {
        seen.add(s.code);
        baseOptions.push({ value: s.code, label: s.name || s.code });
      }
    }
    const prevLang = subLangSelect.value || state.settings.subtitle_language;
    subLangSelect.innerHTML = baseOptions
      .map((o) => `<option value="${escapeHtml(o.value)}">${escapeHtml(o.label)}</option>`)
      .join('');
    if (baseOptions.some((o) => o.value === prevLang)) {
      subLangSelect.value = prevLang;
    }

    if (subs.length === 0) {
      subNote.textContent = 'No subtitles reported by extractor for this media.';
    } else {
      subNote.textContent = `${subs.length} subtitle track(s) available.`;
    }

    renderQualityTiles();
  }

  function renderStats() {
    const active = state.queue.filter((j) => ['Downloading', 'Extracting', 'Processing'].includes(j.status));
    const completed = state.queue.filter((j) => j.status === 'Completed');
    const totalSpeed = active.reduce((acc, j) => acc + (j.speed_bytes_per_sec || 0), 0);

    statSpeed.textContent = formatSpeed(totalSpeed);
    statActive.textContent = String(active.length);
    statCompleted.textContent = String(completed.length);
  }

  function syncSubtitleControlsState() {
    const isOff = subModeSelect.value === 'off';
    subLangSelect.disabled = isOff;
    subTypeSelect.disabled = isOff;
  }

  function syncSettingsUI() {
    savePathInput.value = state.settings.default_save_path || '';
    const mode = state.settings.subtitle_mode || (state.settings.subtitles_enabled ? 'separate' : 'off');
    subModeSelect.value = mode;
    subLangSelect.value = state.settings.subtitle_language || 'en';
    subTypeSelect.value = state.settings.subtitle_type || 'both';
    syncSubtitleControlsState();
    quickParallelSelect.value = String(state.settings.parallel_downloads || 2);
    quickDuplicateToggle.checked = Boolean(state.settings.duplicate_warning);

    const prof = state.settings.network_profile;
    if (prof === 'unlimited' || !state.settings.bandwidth_limit_kbps) {
      quickSpeedLabel.textContent = 'Unlimited';
    } else {
      const mbps = (state.settings.bandwidth_limit_kbps / 1024).toFixed(2);
      quickSpeedLabel.textContent = `${mbps} MB/s`;
    }
  }

  async function inspectCurrentUrl() {
    const url = urlInput.value.trim();
    if (!url) {
      showToast('Please enter a media URL.', 'warning');
      return;
    }
    inspectBtn.disabled = true;
    inspectBtn.textContent = 'Inspecting...';
    try {
      const media = await api.inspectMedia(url);
      state.inspectedMedia = media;
      state.selectedFormatId = null;
      renderMediaPreview(media);
      showToast('Media metadata loaded.', 'success');
    } catch (err) {
      showToast(err?.message || 'Failed to inspect URL.', 'error');
    } finally {
      inspectBtn.disabled = false;
      inspectBtn.textContent = 'Inspect link';
    }
  }

  function buildDownloadRequest() {
    const media = state.inspectedMedia;
    const formats = state.mediaMode === 'video' ? media.video_formats : media.audio_formats;
    const fmt = formats.find((f) => f.format_id === state.selectedFormatId);
    if (!fmt) throw new Error('Select a quality format first.');

    const savePath = savePathInput.value.trim();
    if (!savePath) throw new Error('Select a save folder first.');

    return {
      url: media.url,
      media_id: media.media_id || null,
      title: media.title,
      media_mode: state.mediaMode,
      format_id: fmt.format_id,
      quality_label: fmt.quality_label,
      format_ext: fmt.ext,
      estimated_size: fmt.estimated_size || null,
      subtitles_enabled: subModeSelect.value !== 'off',
      subtitle_mode: subModeSelect.value,
      subtitle_language: subLangSelect.value,
      subtitle_type: subTypeSelect.value,
      save_path: savePath,
    };
  }

  async function submitDownload(immediate) {
    try {
      const req = buildDownloadRequest();
      if (immediate) {
        await api.downloadNow(req);
        showToast('Download started.', 'success');
      } else {
        await api.addToQueue(req);
        showToast('Added to download queue.', 'info');
      }
    } catch (err) {
      showToast(err?.message || 'Could not create download job.', 'error');
    }
  }

  // Event listeners
  inspectBtn.addEventListener('click', inspectCurrentUrl);
  urlInput.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') inspectCurrentUrl();
  });

  pasteBtn.addEventListener('click', async () => {
    try {
      const text = await navigator.clipboard.readText();
      if (text) {
        urlInput.value = text.trim();
        showToast('Pasted URL from clipboard.', 'info');
      }
    } catch {
      showToast('Clipboard read permission denied.', 'warning');
    }
  });

  dropZone.addEventListener('dragover', (e) => {
    e.preventDefault();
    dropZone.classList.add('drag-over');
  });
  dropZone.addEventListener('dragleave', () => dropZone.classList.remove('drag-over'));
  dropZone.addEventListener('drop', (e) => {
    e.preventDefault();
    dropZone.classList.remove('drag-over');
    const dropped = e.dataTransfer?.getData('text/uri-list') || e.dataTransfer?.getData('text/plain');
    if (dropped) {
      urlInput.value = dropped.trim();
      inspectCurrentUrl();
    }
  });

  document.querySelectorAll('[data-media-mode]').forEach((btn) => {
    btn.addEventListener('click', () => {
      state.mediaMode = btn.dataset.mediaMode;
      document.querySelectorAll('[data-media-mode]').forEach((b) =>
        b.classList.toggle('active', b.dataset.mediaMode === state.mediaMode)
      );
      renderQualityTiles();
    });
  });

  browseFolderBtn.addEventListener('click', async () => {
    try {
      const chosen = await api.browseFolder();
      if (chosen) {
        savePathInput.value = chosen;
        state.settings.default_save_path = chosen;
        await api.updateSettings(state.settings);
      }
    } catch (err) {
      showToast(err?.message || 'Folder picker failed.', 'error');
    }
  });

  [subModeSelect, subLangSelect, subTypeSelect].forEach((el) => {
    el.addEventListener('change', async () => {
      state.settings.subtitle_mode = subModeSelect.value;
      state.settings.subtitles_enabled = subModeSelect.value !== 'off';
      state.settings.subtitle_language = subLangSelect.value;
      state.settings.subtitle_type = subTypeSelect.value;
      syncSubtitleControlsState();
      await api.updateSettings(state.settings).catch(() => {});
    });
  });

  addToQueueBtn.addEventListener('click', () => submitDownload(false));
  downloadNowBtn.addEventListener('click', () => submitDownload(true));

  quickChangeSpeedBtn.addEventListener('click', () => {
    navigateTo('settings');
    document.querySelector('[data-settings-tab="network"]')?.click();
  });

  quickParallelSelect.addEventListener('change', async () => {
    const count = Number(quickParallelSelect.value);
    try {
      state.settings = await api.setParallelDownloads(count);
      showToast(`Parallel downloads set to ${count}.`, 'info');
    } catch (err) {
      showToast(err?.message || 'Failed to update parallel limit.', 'error');
    }
  });

  quickDuplicateToggle.addEventListener('change', async () => {
    state.settings.duplicate_warning = quickDuplicateToggle.checked;
    try {
      state.settings = await api.updateSettings(state.settings);
    } catch (err) {
      showToast(err?.message || 'Failed to save duplicate setting.', 'error');
    }
  });

  subscribe('queue', renderStats);
  subscribe('settings', syncSettingsUI);
  onBackendEvent('clipboard:url-detected', (payload) => {
    if (!payload?.url) return;
    if (confirm(`Clipboard URL detected:\n${payload.url}\n\nLoad this link into Flux?`)) {
      urlInput.value = payload.url;
      navigateTo('downloads');
      inspectCurrentUrl();
    }
  });

  syncSettingsUI();
  renderStats();
}

export function escapeHtml(str) {
  return String(str ?? '')
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;');
}
