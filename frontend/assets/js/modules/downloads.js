import { api } from '../api.js';
import { onBackendEvent } from '../events.js';
import { formatBytes, formatDuration, formatSpeed, state, subscribe } from '../state.js';
import { navigateTo } from '../navigation.js';

export function initDownloadsModule({ showToast }) {
  const urlInput = document.getElementById('media-url-input');
  const pasteBtn = document.getElementById('paste-url-btn');
  const inspectBtn = document.getElementById('inspect-url-btn');
  const dropZone = document.getElementById('url-drop-zone');

  const singlePreviewEl = document.getElementById('single-media-preview');
  const thumbBox = document.getElementById('media-thumb-box');
  const titleEl = document.getElementById('media-title');
  const metaSubEl = document.getElementById('media-meta-sub');
  const playlistPreviewEl = document.getElementById('downloads-playlist-preview');
  const playlistTitleEl = document.getElementById('downloads-playlist-title');
  const playlistSubtitleEl = document.getElementById('downloads-playlist-subtitle');
  const playlistListEl = document.getElementById('downloads-playlist-list');
  const playlistSummaryEl = document.getElementById('downloads-pl-summary');
  const playlistEstimateBtn = document.getElementById('downloads-pl-estimate-btn');
  const playlistEstimateStatusEl = document.getElementById('downloads-pl-estimate-status');
  const playlistEstimateCancelBtn = document.getElementById('downloads-pl-estimate-cancel-btn');
  const playlistSelectAllBtn = document.getElementById('downloads-pl-select-all');
  const playlistClearAllBtn = document.getElementById('downloads-pl-clear-all');
  const formatChipsContainer = document.getElementById('format-chips-container');
  const selectedAudioIndicator = document.getElementById('selected-audio-indicator');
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

  // Lazy playlist format cache & state
  const plVideoInfo = new Map();
  const plRowNodes = new Map();
  const plFetchQueue = [];
  const plInFlightIds = new Set();
  let plObserver = null;
  let plToken = 0;
  let plCeilingHeight = 1080;
  let plContainer = 'mp4';
  let plFreeDiskInfo = { free_bytes: null, drive_label: '' };
  let plRafScheduled = false;
  let plEstimateAbort = false;
  let plEstimatingAll = false;

  function plSizeAt(videoId, ceilingHeight, container) {
    const info = plVideoInfo.get(videoId);
    if (!info || info.status !== 'ready' || !info.formats?.length) {
      return { bytes: null, actualHeight: null, approx: false };
    }
    const audioFormats = info.formats.filter((f) => !f.height && f.acodec && f.acodec !== 'none');
    const bestAudio = audioFormats.reduce((best, f) => {
      const sz = f.filesize ?? f.approx ?? 0;
      const bestSz = best ? (best.filesize ?? best.approx ?? 0) : -1;
      return sz > bestSz ? f : best;
    }, null);

    if (container === 'audio') {
      if (!bestAudio) return { bytes: null, actualHeight: null, approx: false };
      const bytes = bestAudio.filesize ?? bestAudio.approx ?? null;
      return { bytes, actualHeight: null, approx: bestAudio.filesize == null && bestAudio.approx != null };
    }

    const videoFormats = info.formats.filter((f) => f.height && f.height <= ceilingHeight);
    if (videoFormats.length === 0) return { bytes: null, actualHeight: null, approx: false };
    videoFormats.sort((a, b) => {
      const aMatch = a.ext === container ? 1 : 0;
      const bMatch = b.ext === container ? 1 : 0;
      if (aMatch !== bMatch) return bMatch - aMatch;
      if ((b.height || 0) !== (a.height || 0)) return (b.height || 0) - (a.height || 0);
      return (b.tbr || 0) - (a.tbr || 0);
    });
    const bestVideo = videoFormats[0];
    const vBytes = bestVideo.filesize ?? bestVideo.approx ?? null;
    const needsAudio = !bestVideo.acodec || bestVideo.acodec === 'none';
    const aBytes = needsAudio && bestAudio ? (bestAudio.filesize ?? bestAudio.approx ?? 0) : 0;
    const bytes = vBytes != null ? vBytes + aBytes : null;
    const approx = (bestVideo.filesize == null && bestVideo.approx != null)
      || (needsAudio && bestAudio && bestAudio.filesize == null && bestAudio.approx != null);
    return { bytes, actualHeight: bestVideo.height || null, approx };
  }

  function plTotalSizeForSelected(selectedIds, ceilingHeight, container) {
    let totalBytes = 0;
    let approx = false;
    let readyCount = 0;
    let loadingCount = 0;
    let pendingCount = 0;
    let errorCount = 0;
    for (const id of selectedIds) {
      const info = plVideoInfo.get(id);
      if (!info || info.status === 'pending') { pendingCount += 1; continue; }
      if (info.status === 'loading') { loadingCount += 1; continue; }
      if (info.status === 'error') { errorCount += 1; continue; }
      readyCount += 1;
      const res = plSizeAt(id, ceilingHeight, container);
      if (res.bytes != null) {
        totalBytes += res.bytes;
        if (res.approx) approx = true;
      }
    }
    return { totalBytes, approx, readyCount, loadingCount, pendingCount, errorCount };
  }

  function plUpdateRowMeta(videoId) {
    const nodes = plRowNodes.get(videoId);
    const info = plVideoInfo.get(videoId);
    if (!nodes || !info) return;
    const durText = formatDuration(info.duration);
    if (info.status === 'error') {
      nodes.metaEl.innerHTML = `<span style="color:var(--danger);">unavailable</span>`;
      if (nodes.cb) { nodes.cb.checked = false; nodes.cb.disabled = true; }
      state.downloadsPlaylistSelectedIds.delete(videoId);
      return;
    }
    if (info.status === 'loading') {
      nodes.metaEl.textContent = `${durText} · …`;
      return;
    }
    if (info.status === 'pending') {
      nodes.metaEl.textContent = durText;
      return;
    }
    const modeContainer = state.mediaMode === 'audio' ? 'audio' : plContainer;
    const res = plSizeAt(videoId, plCeilingHeight, modeContainer);
    const parts = [durText];
    if (res.bytes != null) parts.push(`${res.approx ? '≈ ' : ''}${formatBytes(res.bytes)}`);
    else parts.push('size unknown');
    if (modeContainer !== 'audio' && res.actualHeight && res.actualHeight < plCeilingHeight) {
      parts.push(`${res.actualHeight}p max`);
    }
    nodes.metaEl.textContent = parts.join(' · ');
  }

  function plScheduleUiUpdate() {
    if (plRafScheduled) return;
    plRafScheduled = true;
    requestAnimationFrame(() => {
      plRafScheduled = false;
      for (const id of plRowNodes.keys()) plUpdateRowMeta(id);
      updatePlaylistSummary();
      if (state.downloadsPlaylist) renderQualityTiles();
    });
  }

  function plProcessFetchQueue(token) {
    while (plInFlightIds.size < 3 && plFetchQueue.length > 0) {
      if (token !== plToken) return;
      const videoId = plFetchQueue.shift();
      const info = plVideoInfo.get(videoId);
      if (!info || info.status !== 'pending' || !state.downloadsPlaylistSelectedIds.has(videoId)) continue;
      info.status = 'loading';
      plInFlightIds.add(videoId);
      plScheduleUiUpdate();
      api.fetchVideoFormatsLazy(info.url, videoId)
        .then((res) => {
          if (token !== plToken) return;
          if (res?.status === 'ready') { info.status = 'ready'; info.formats = res.formats || []; }
          else { info.status = 'error'; info.error = res?.error || 'Unavailable'; }
        })
        .catch((err) => {
          if (token !== plToken) return;
          info.status = 'error';
          info.error = err?.message || 'Failed';
        })
        .finally(() => {
          plInFlightIds.delete(videoId);
          if (token === plToken) {
            plScheduleUiUpdate();
            plProcessFetchQueue(token);
          }
        });
    }
  }

  function plEnqueueLazyFetch(videoId) {
    const info = plVideoInfo.get(videoId);
    if (!info || info.status !== 'pending') return;
    if (!plFetchQueue.includes(videoId) && !plInFlightIds.has(videoId)) {
      plFetchQueue.push(videoId);
      plProcessFetchQueue(plToken);
    }
  }

  function updateActionButtonsState() {
    const hasFormat = Boolean(state.selectedFormatId);
    if (state.downloadsPlaylist) {
      const hasSelection = state.downloadsPlaylistSelectedIds.size > 0;
      const modeContainer = state.mediaMode === 'audio' ? 'audio' : plContainer;
      const totals = plTotalSizeForSelected(state.downloadsPlaylistSelectedIds, plCeilingHeight, modeContainer);
      const overSpace = plFreeDiskInfo.free_bytes != null && totals.totalBytes > plFreeDiskInfo.free_bytes;
      addToQueueBtn.disabled = !(hasFormat && hasSelection && !overSpace);
      downloadNowBtn.disabled = !(hasFormat && hasSelection && !overSpace);
    } else {
      addToQueueBtn.disabled = !(state.inspectedMedia && hasFormat);
      downloadNowBtn.disabled = !(state.inspectedMedia && hasFormat);
    }
  }

  function getChosenAudioFormat(media) {
    const audioFormats = media?.audio_formats || [];
    if (audioFormats.length === 0) return null;
    const savedId = state.selectedFormats?.audio?.id;
    return audioFormats.find((f) => f.format_id === savedId)
      || audioFormats.find((f) => f.is_best)
      || audioFormats[0];
  }

  function renderAudioIndicator(media) {
    if (!selectedAudioIndicator) return;
    const audioFmt = getChosenAudioFormat(media);
    if (!media || !audioFmt) {
      selectedAudioIndicator.classList.add('hidden');
      selectedAudioIndicator.textContent = '';
      return;
    }
    const ext = (audioFmt.ext || '').toUpperCase();
    const label = `${audioFmt.quality_label || audioFmt.format_id}${ext ? ` (${ext})` : ''}`;
    selectedAudioIndicator.textContent = state.mediaMode === 'audio'
      ? `Selected audio: ${label}`
      : `Audio track for video: ${label}`;
    selectedAudioIndicator.classList.remove('hidden');
  }

  function renderQualityTiles() {
    const media = state.inspectedMedia;
    if (!media) {
      formatChipsContainer.innerHTML = '';
      tilesContainer.innerHTML = `<div class="empty-state" style="grid-column:1/-1;padding:14px;">Inspect a media link to load available formats.</div>`;
      state.selectedFormatExt = null;
      state.selectedFormatId = null;
      renderAudioIndicator(null);
      updateActionButtonsState();
      return;
    }

    const mode = state.mediaMode;
    const modeSel = state.selectedFormats[mode] || { ext: null, id: null };
    const formats = mode === 'video' ? media.video_formats : media.audio_formats;
    if (!formats || formats.length === 0) {
      formatChipsContainer.innerHTML = '';
      tilesContainer.innerHTML = `<div class="empty-state" style="grid-column:1/-1;padding:14px;">No ${mode} formats available for this media.</div>`;
      modeSel.ext = null;
      modeSel.id = null;
      state.selectedFormatExt = null;
      state.selectedFormatId = null;
      renderAudioIndicator(media);
      updateActionButtonsState();
      return;
    }

    const groups = new Map();
    for (const fmt of formats) {
      const ext = (fmt.ext || 'unknown').toUpperCase();
      if (!groups.has(ext)) groups.set(ext, []);
      groups.get(ext).push(fmt);
    }

    if (!modeSel.ext || !groups.has(modeSel.ext)) {
      const best = formats.find((f) => f.is_best) || formats[0];
      modeSel.ext = (best.ext || 'unknown').toUpperCase();
    }
    state.selectedFormatExt = modeSel.ext;

    formatChipsContainer.innerHTML = '';
    for (const ext of groups.keys()) {
      const chip = document.createElement('button');
      chip.type = 'button';
      chip.className = `format-chip ${ext === modeSel.ext ? 'selected' : ''}`;
      chip.textContent = ext;
      chip.addEventListener('click', () => {
        modeSel.ext = ext;
        modeSel.id = null;
        state.selectedFormatExt = ext;
        state.selectedFormatId = null;
        renderQualityTiles();
      });
      formatChipsContainer.appendChild(chip);
    }

    const activeFormats = groups.get(modeSel.ext) || [];
    if (!activeFormats.some((f) => f.format_id === modeSel.id)) {
      const best = activeFormats.find((f) => f.is_best) || activeFormats[0];
      modeSel.id = best.format_id;
    }
    state.selectedFormatId = modeSel.id;

    const chosenAudio = mode === 'video' ? getChosenAudioFormat(media) : null;
    const extraAudioSize = chosenAudio?.estimated_size ? Number(chosenAudio.estimated_size) : 0;

    tilesContainer.innerHTML = '';
    for (const fmt of activeFormats) {
      const tile = document.createElement('button');
      tile.type = 'button';
      tile.className = `quality-tile ${fmt.format_id === modeSel.id ? 'selected' : ''}`;
      let sizeText = 'Size unknown';
      let fpsText = fmt.fps ? ` · ${fmt.fps}fps` : '';
      if (state.downloadsPlaylist) {
        fpsText = '';
        const hMatch = String(fmt.quality_label || '').match(/(\d{3,4})p/);
        const h = hMatch ? Number(hMatch[1]) : 2160;
        const c = state.mediaMode === 'audio' ? 'audio' : (fmt.ext || 'mp4').toLowerCase();
        const totals = plTotalSizeForSelected(state.downloadsPlaylistSelectedIds, h, c);
        if (state.downloadsPlaylistSelectedIds.size === 0) {
          sizeText = '0 selected';
        } else if (totals.totalBytes > 0) {
          const extra = totals.loadingCount > 0 ? ` + ${totals.loadingCount} loading` : (totals.pendingCount > 0 ? ' (partial)' : '');
          sizeText = `≈ ${formatBytes(totals.totalBytes)} total${extra}`;
        } else {
          sizeText = totals.loadingCount > 0 ? `Loading (${totals.loadingCount})...` : 'Size pending';
        }
      } else {
        const totalSize = fmt.estimated_size ? Number(fmt.estimated_size) + extraAudioSize : 0;
        sizeText = totalSize > 0 ? formatBytes(totalSize) : 'Size unknown';
      }
      tile.innerHTML = `
        ${fmt.is_best ? '<span class="quality-best-badge">Best</span>' : ''}
        <span class="quality-tile-label">${escapeHtml(fmt.quality_label)}${escapeHtml(fpsText)}</span>
        <span class="quality-tile-sub">${escapeHtml(sizeText)}</span>
      `;
      tile.addEventListener('click', () => {
        modeSel.id = fmt.format_id;
        state.selectedFormatId = fmt.format_id;
        if (state.downloadsPlaylist) {
          const hMatch = String(fmt.quality_label || '').match(/(\d{3,4})p/);
          if (hMatch) plCeilingHeight = Number(hMatch[1]);
          plContainer = (fmt.ext || 'mp4').toLowerCase();
          plScheduleUiUpdate();
        }
        renderQualityTiles();
      });
      tilesContainer.appendChild(tile);
    }

    renderAudioIndicator(media);
    updateActionButtonsState();
  }

  let playlistRenderToken = 0;

  function updatePlaylistSummary() {
    const pl = state.downloadsPlaylist;
    if (!pl) return;
    const count = state.downloadsPlaylistSelectedIds.size;
    playlistSubtitleEl.textContent = `${count} of ${pl.items.length} selected`;
    if (playlistSummaryEl) {
      if (count === 0) {
        playlistSummaryEl.textContent = 'Select at least one video';
        playlistSummaryEl.classList.remove('summary-warning');
      } else {
        const modeContainer = state.mediaMode === 'audio' ? 'audio' : plContainer;
        const totals = plTotalSizeForSelected(state.downloadsPlaylistSelectedIds, plCeilingHeight, modeContainer);
        const qualLabel = state.mediaMode === 'audio' ? 'Audio' : `${plCeilingHeight}p ${plContainer.toUpperCase()}`;
        const notCalc = totals.pendingCount + totals.loadingCount;
        const sizePart = totals.totalBytes > 0
          ? `≈ ${formatBytes(totals.totalBytes)}${notCalc > 0 ? ` + ${notCalc} not calculated yet` : ''}`
          : `${notCalc} not calculated yet`;
        const diskPart = plFreeDiskInfo.free_bytes != null
          ? ` · ${formatBytes(plFreeDiskInfo.free_bytes)} free${plFreeDiskInfo.drive_label ? ` on ${plFreeDiskInfo.drive_label}` : ''}`
          : '';
        const overSpace = plFreeDiskInfo.free_bytes != null && totals.totalBytes > plFreeDiskInfo.free_bytes;
        playlistSummaryEl.textContent = `${count} selected · ${qualLabel} · ${sizePart}${diskPart}`;
        playlistSummaryEl.classList.toggle('summary-warning', overSpace);
      }
    }
    updateActionButtonsState();
  }

  function renderPlaylistPreview() {
    const pl = state.downloadsPlaylist;
    if (!pl || !pl.items?.length) {
      playlistPreviewEl.style.display = 'none';
      singlePreviewEl.style.display = '';
      return;
    }

    singlePreviewEl.style.display = 'none';
    playlistPreviewEl.style.display = '';
    playlistTitleEl.textContent = `${pl.title || 'Playlist'} (${pl.items.length} items)`;
    updatePlaylistSummary();

    playlistRenderToken += 1;
    const token = playlistRenderToken;
    playlistListEl.innerHTML = '';

    const items = pl.items;
    const CHUNK_SIZE = 120;
    let index = 0;

    function appendChunk() {
      if (token !== playlistRenderToken) return;
      const frag = document.createDocumentFragment();
      const end = Math.min(index + CHUNK_SIZE, items.length);
      for (; index < end; index += 1) {
        const item = items[index];
        const row = document.createElement('label');
        row.className = 'downloads-playlist-row';
      row.dataset.videoId = item.id;
        const checked = state.downloadsPlaylistSelectedIds.has(item.id) ? 'checked' : '';
        const disabled = item.available === false ? 'disabled' : '';
        row.innerHTML = `
          <input type="checkbox" data-pl-id="${escapeHtml(item.id)}" ${checked} ${disabled} />
          <div class="downloads-playlist-row-info">
            <div class="downloads-playlist-row-title">${escapeHtml(item.title || item.id)}</div>
            <div class="downloads-playlist-row-meta"></div>
          </div>
        `;
        const cb = row.querySelector('input');
        const metaEl = row.querySelector('.downloads-playlist-row-meta');
        plRowNodes.set(item.id, { row, cb, metaEl });
        plUpdateRowMeta(item.id);
        if (plObserver) plObserver.observe(row);
        if (state.downloadsPlaylistSelectedIds.has(item.id)) {
          plEnqueueLazyFetch(item.id);
        }
        frag.appendChild(row);
      }
      playlistListEl.appendChild(frag);
      if (index < items.length) {
        requestAnimationFrame(appendChunk);
      }
    }

    appendChunk();
  }

  function renderMediaPreview(media) {
    playlistPreviewEl.style.display = 'none';
    singlePreviewEl.style.display = '';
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

  function isPlaylistUrl(url) {
    return /[?&]list=/i.test(url) || /\/playlist\b/i.test(url);
  }

  function buildFallbackFormatsMedia(url, title) {
    return {
      url,
      title: title || 'Playlist',
      video_formats: [
        { format_id: 'bestvideo+bestaudio/best', quality_label: 'Best available', ext: 'mp4', is_best: true },
        { format_id: 'bestvideo[height<=1080]+bestaudio/best[height<=1080]', quality_label: '1080p', ext: 'mp4', is_best: false },
        { format_id: 'bestvideo[height<=720]+bestaudio/best[height<=720]', quality_label: '720p', ext: 'mp4', is_best: false },
        { format_id: 'bestvideo[height<=480]+bestaudio/best[height<=480]', quality_label: '480p', ext: 'mp4', is_best: false },
        { format_id: 'bestvideo[ext=webm]+bestaudio[ext=webm]/best[ext=webm]', quality_label: 'Best WebM', ext: 'webm', is_best: false },
      ],
      audio_formats: [
        { format_id: 'bestaudio[ext=m4a]/bestaudio', quality_label: 'Best M4A', ext: 'm4a', is_best: true },
        { format_id: 'bestaudio[ext=opus]/bestaudio', quality_label: 'Best Opus', ext: 'opus', is_best: false },
        { format_id: 'bestaudio/best', quality_label: 'Best MP3', ext: 'mp3', is_best: false },
      ],
      subtitles: [],
    };
  }

  let inspectRequestToken = 0;
  let isInspecting = false;

  function setInspectButtonFetching(fetching) {
    isInspecting = fetching;
    pasteBtn.disabled = fetching;
    if (fetching) {
      inspectBtn.classList.remove('btn-primary');
      inspectBtn.classList.add('btn-danger');
      inspectBtn.textContent = 'Cancel fetch';
      inspectBtn.disabled = false;
    } else {
      inspectBtn.classList.remove('btn-danger');
      inspectBtn.classList.add('btn-primary');
      inspectBtn.textContent = 'Inspect link';
      inspectBtn.disabled = false;
    }
  }

  async function inspectCurrentUrl() {
    if (isInspecting) {
      inspectRequestToken += 1;
      setInspectButtonFetching(false);
      showToast('Fetch cancelled.', 'info');
      return;
    }

    const url = urlInput.value.trim();
    if (!url) {
      showToast('Please enter a media URL.', 'warning');
      return;
    }
    const token = ++inspectRequestToken;
    setInspectButtonFetching(true);
    formatChipsContainer.innerHTML = '';
    tilesContainer.innerHTML = '<div class="skeleton-row"></div><div class="skeleton-row"></div><div class="skeleton-row"></div><div class="skeleton-row"></div>';
    try {
      if (isPlaylistUrl(url)) {
        try {
          const pl = await api.getPlaylistItems(url);
          if (token !== inspectRequestToken) return;
          if (pl && pl.items?.length > 0) {
            plToken += 1;
            plFetchQueue.length = 0;
            plInFlightIds.clear();
            plVideoInfo.clear();
            plRowNodes.clear();
            if (plObserver) plObserver.disconnect();
            plObserver = new IntersectionObserver((entries) => {
              for (const entry of entries) {
                if (entry.isIntersecting) {
                  const id = entry.target.dataset.videoId;
                  if (id && state.downloadsPlaylistSelectedIds.has(id)) plEnqueueLazyFetch(id);
                }
              }
            }, { root: playlistListEl, threshold: 0.05 });

            for (const item of pl.items) {
              const itemUrl = item.url || `https://www.youtube.com/watch?v=${item.id}`;
              plVideoInfo.set(item.id, {
                title: item.title || item.id,
                duration: item.duration_seconds,
                url: itemUrl,
                status: item.available === false ? 'error' : 'pending',
                formats: [],
                error: item.available === false ? 'Unavailable' : null,
              });
            }
            const sp = savePathInput.value.trim() || state.settings.default_save_path || 'C:\\';
            api.getFreeDiskSpace(sp).then((info) => {
              if (info) plFreeDiskInfo = info;
              updatePlaylistSummary();
            }).catch(() => {});

            state.downloadsPlaylist = pl;
            state.downloadsPlaylistSelectedIds = new Set(
              pl.items.filter((i) => i.available !== false).map((i) => i.id)
            );
            state.selectedFormatExt = null;
            state.selectedFormatId = null;
            state.selectedFormats = { video: { ext: null, id: null }, audio: { ext: null, id: null } };
            renderPlaylistPreview();

            const firstAvailable = pl.items.find((i) => i.available !== false) || pl.items[0];
            const firstUrl = firstAvailable?.url || (firstAvailable?.id ? `https://www.youtube.com/watch?v=${firstAvailable.id}` : url);
            try {
              const firstMedia = await api.inspectMedia(firstUrl);
              if (token !== inspectRequestToken) return;
              state.inspectedMedia = firstMedia;
            } catch {
              if (token !== inspectRequestToken) return;
              state.inspectedMedia = buildFallbackFormatsMedia(url, pl.title);
            }
            renderQualityTiles();
            showToast(`Loaded ${pl.items.length} playlist item(s).`, 'success');
            return;
          }
        } catch {
          if (token !== inspectRequestToken) return;
          // Fall back to single media inspection
        }
      }

      state.downloadsPlaylist = null;
      state.downloadsPlaylistSelectedIds.clear();
      const media = await api.inspectMedia(url);
      if (token !== inspectRequestToken) return;
      state.inspectedMedia = media;
      state.selectedFormatExt = null;
      state.selectedFormatId = null;
      state.selectedFormats = { video: { ext: null, id: null }, audio: { ext: null, id: null } };
      renderMediaPreview(media);
      showToast('Media metadata loaded.', 'success');
    } catch (err) {
      if (token !== inspectRequestToken) return;
      showToast(err?.message || 'Failed to inspect URL.', 'error');
    } finally {
      if (token === inspectRequestToken) {
        setInspectButtonFetching(false);
      }
    }
  }

  function getSelectedFormat() {
    const media = state.inspectedMedia;
    if (!media) throw new Error('Inspect a media link first.');
    const formats = state.mediaMode === 'video' ? media.video_formats : media.audio_formats;
    const fmt = (formats || []).find((f) => f.format_id === state.selectedFormatId);
    if (!fmt) throw new Error('Select a quality format first.');
    return fmt;
  }

  function buildDownloadRequest(overrideMedia = null) {
    const media = overrideMedia || state.inspectedMedia;
    const fmt = getSelectedFormat();

    const savePath = savePathInput.value.trim();
    if (!savePath) throw new Error('Select a save folder first.');

    const audioFmt = getChosenAudioFormat(state.inspectedMedia);
    const audioLabel = audioFmt
      ? `${audioFmt.quality_label || audioFmt.format_id}${audioFmt.ext ? ` (${audioFmt.ext.toUpperCase()})` : ''}`
      : null;

    const baseSize = fmt.estimated_size ? Number(fmt.estimated_size) : 0;
    const audioSize = state.mediaMode === 'video' && audioFmt?.estimated_size ? Number(audioFmt.estimated_size) : 0;
    const totalEstimatedSize = baseSize > 0 ? baseSize + audioSize : null;

    return {
      url: media.url,
      media_id: media.media_id || null,
      title: media.title,
      media_mode: state.mediaMode,
      format_id: fmt.format_id,
      quality_label: fmt.quality_label,
      format_ext: fmt.ext,
      audio_format_id: audioFmt ? audioFmt.format_id : null,
      audio_label: audioLabel,
      estimated_size: overrideMedia ? null : totalEstimatedSize,
      subtitles_enabled: subModeSelect.value !== 'off',
      subtitle_mode: subModeSelect.value,
      subtitle_language: subLangSelect.value,
      subtitle_type: subTypeSelect.value,
      save_path: savePath,
      playlist_id: overrideMedia?.playlist_id || null,
      playlist_title: overrideMedia?.playlist_title || null,
      thumbnail_url: overrideMedia?.thumbnail_url ?? media.thumbnail_url ?? null,
    };
  }

  async function submitDownload(immediate) {
    try {
      if (state.downloadsPlaylist) {
        const selectedItems = state.downloadsPlaylist.items.filter(
          (i) => i.available !== false && state.downloadsPlaylistSelectedIds.has(i.id)
        );
        if (selectedItems.length === 0) {
          throw new Error('Select at least one playlist item.');
        }
        const plId = state.downloadsPlaylist.id || state.downloadsPlaylist.url || 'playlist';
        const plTitle = state.downloadsPlaylist.title || 'Playlist';
        let submitted = 0;
        for (const item of selectedItems) {
          const itemUrl = item.url || `https://www.youtube.com/watch?v=${item.id}`;
          const req = buildDownloadRequest({
            url: itemUrl,
            media_id: item.id,
            title: item.title || item.id,
            playlist_id: plId,
            playlist_title: plTitle,
          });
          if (immediate) {
            await api.downloadNow(req);
          } else {
            await api.addToQueue(req);
          }
          submitted += 1;
        }
        urlInput.value = '';
        showToast(
          immediate ? `Started ${submitted} download(s).` : `Added ${submitted} item(s) to queue.`,
          immediate ? 'success' : 'info'
        );
        return;
      }

      const req = buildDownloadRequest();
      if (immediate) {
        await api.downloadNow(req);
        urlInput.value = '';
        showToast('Download started.', 'success');
      } else {
        await api.addToQueue(req);
        urlInput.value = '';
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

  playlistListEl.addEventListener('change', (e) => {
    const cb = e.target;
    if (!(cb instanceof HTMLInputElement) || !cb.dataset.plId) return;
    if (cb.checked) state.downloadsPlaylistSelectedIds.add(cb.dataset.plId);
    else state.downloadsPlaylistSelectedIds.delete(cb.dataset.plId);
    updatePlaylistSummary();
  });

  playlistSelectAllBtn.addEventListener('click', () => {
    const pl = state.downloadsPlaylist;
    if (!pl?.items) return;
    state.downloadsPlaylistSelectedIds = new Set(
      pl.items.filter((i) => i.available !== false).map((i) => i.id)
    );
    playlistListEl.querySelectorAll('input[type="checkbox"]:not(:disabled)').forEach((cb) => {
      cb.checked = true;
    });
    updatePlaylistSummary();
  });

  playlistClearAllBtn.addEventListener('click', () => {
    state.downloadsPlaylistSelectedIds.clear();
    playlistListEl.querySelectorAll('input[type="checkbox"]').forEach((cb) => {
      cb.checked = false;
    });
    updatePlaylistSummary();
  });

  if (playlistEstimateBtn) {
    playlistEstimateBtn.addEventListener('click', async () => {
      if (plEstimatingAll || !state.downloadsPlaylist?.items?.length) return;
      const token = plToken;
      plEstimatingAll = true;
      plEstimateAbort = false;
      playlistEstimateBtn.disabled = true;
      playlistEstimateStatusEl?.classList.remove('hidden');
      playlistEstimateCancelBtn?.classList.remove('hidden');

      const targets = Array.from(state.downloadsPlaylistSelectedIds).filter(
        (id) => plVideoInfo.get(id)?.status === 'pending'
      );
      let done = 0;
      if (playlistEstimateStatusEl) playlistEstimateStatusEl.textContent = `0 of ${targets.length}`;
      let idx = 0;
      async function worker() {
        while (!plEstimateAbort && token === plToken && idx < targets.length) {
          const id = targets[idx++];
          const info = plVideoInfo.get(id);
          if (!info || info.status !== 'pending') continue;
          info.status = 'loading';
          plScheduleUiUpdate();
          try {
            const res = await api.fetchVideoFormatsLazy(info.url, id);
            if (token !== plToken) return;
            if (res?.status === 'ready') { info.status = 'ready'; info.formats = res.formats || []; }
            else { info.status = 'error'; info.error = res?.error || 'Unavailable'; }
          } catch (err) {
            if (token !== plToken) return;
            info.status = 'error';
            info.error = err?.message || 'Failed';
          }
          done += 1;
          if (playlistEstimateStatusEl) playlistEstimateStatusEl.textContent = `${done} of ${targets.length}`;
          plScheduleUiUpdate();
        }
      }
      await Promise.all([worker(), worker(), worker()]);
      plEstimatingAll = false;
      playlistEstimateBtn.disabled = false;
      playlistEstimateStatusEl?.classList.add('hidden');
      playlistEstimateCancelBtn?.classList.add('hidden');
      plScheduleUiUpdate();
    });
  }

  if (playlistEstimateCancelBtn) {
    playlistEstimateCancelBtn.addEventListener('click', () => {
      plEstimateAbort = true;
    });
  }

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
