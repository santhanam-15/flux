import { api } from '../api.js';
import { formatBytes, formatDuration, state } from '../state.js';
import { escapeHtml } from './downloads.js';
import { navigateTo } from '../navigation.js';

export function initPlaylistsModule({ showToast }) {
  const urlInput = document.getElementById('playlist-url-input');
  const loadBtn = document.getElementById('load-playlist-btn');
  const selectAllCb = document.getElementById('playlist-select-all');
  const summaryTitle = document.getElementById('playlist-summary-title');
  const summaryLineEl = document.getElementById('playlist-selection-summary');
  const containerSelect = document.getElementById('playlist-container-select');
  const qualityTilesEl = document.getElementById('playlist-quality-tiles');
  const estimateBtn = document.getElementById('playlist-estimate-btn');
  const estimateStatusEl = document.getElementById('playlist-estimate-status');
  const estimateCancelBtn = document.getElementById('playlist-estimate-cancel-btn');
  const queueBtn = document.getElementById('queue-playlist-btn');
  const itemsList = document.getElementById('playlist-items-list');

  // Data model: videoInfo[videoId] = { title, duration, url, status, formats, error }
  const videoInfo = new Map();
  const rowNodes = new Map(); // videoId -> { row, cb, metaEl }
  let playlistToken = 0;
  let selectedCeilingHeight = 1080;
  let selectedContainer = 'mp4';
  let freeDiskInfo = { free_bytes: null, drive_label: '' };
  let rafScheduled = false;
  let estimateAbort = false;
  let estimatingAll = false;
  let observer = null;

  // Concurrency-limited lazy fetch queue (max 3)
  const fetchQueue = [];
  const inFlightIds = new Set();
  const MAX_CONCURRENCY = 3;

  // Pure function: sizeAt(videoId, ceilingHeight, container) -> { bytes, actualHeight, approx }
  function sizeAt(videoId, ceilingHeight, container) {
    const info = videoInfo.get(videoId);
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
    if (videoFormats.length === 0) {
      return { bytes: null, actualHeight: null, approx: false };
    }

    // Prefer matching container, then highest height, then highest tbr/size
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

  // Pure function: totalSizeForSelected(selectedIds, ceilingHeight, container)
  function totalSizeForSelected(selectedIds, ceilingHeight, container) {
    let totalBytes = 0;
    let approx = false;
    let readyCount = 0;
    let loadingCount = 0;
    let pendingCount = 0;
    let errorCount = 0;
    let unknownCount = 0;

    for (const id of selectedIds) {
      const info = videoInfo.get(id);
      if (!info || info.status === 'pending') {
        pendingCount += 1;
        continue;
      }
      if (info.status === 'loading') {
        loadingCount += 1;
        continue;
      }
      if (info.status === 'error') {
        errorCount += 1;
        continue;
      }
      readyCount += 1;
      const res = sizeAt(id, ceilingHeight, container);
      if (res.bytes != null) {
        totalBytes += res.bytes;
        if (res.approx) approx = true;
      } else {
        unknownCount += 1;
      }
    }

    return { totalBytes, approx, readyCount, loadingCount, pendingCount, errorCount, unknownCount };
  }

  function scheduleUiUpdate() {
    if (rafScheduled) return;
    rafScheduled = true;
    requestAnimationFrame(() => {
      rafScheduled = false;
      updateAllRowMeta();
      renderQualityTiles();
      renderSummaryLine();
    });
  }

  function updateRowMeta(videoId) {
    const nodes = rowNodes.get(videoId);
    const info = videoInfo.get(videoId);
    if (!nodes || !info) return;

    const durText = formatDuration(info.duration);
    if (info.status === 'error') {
      nodes.metaEl.innerHTML = `<span style="color:var(--danger);">unavailable</span>`;
      if (nodes.cb) {
        nodes.cb.checked = false;
        nodes.cb.disabled = true;
      }
      state.playlistSelectedIds.delete(videoId);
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

    const res = sizeAt(videoId, selectedCeilingHeight, selectedContainer);
    const parts = [durText];
    if (res.bytes != null) {
      parts.push(`${res.approx ? '≈ ' : ''}${formatBytes(res.bytes)}`);
    } else {
      parts.push('size unknown');
    }
    if (selectedContainer !== 'audio' && res.actualHeight && res.actualHeight < selectedCeilingHeight) {
      parts.push(`${res.actualHeight}p max`);
    }
    nodes.metaEl.textContent = parts.join(' · ');
  }

  function updateAllRowMeta() {
    for (const id of rowNodes.keys()) {
      updateRowMeta(id);
    }
  }

  function getAvailableCeilings() {
    if (selectedContainer === 'audio') return [0];
    const heights = new Set();
    for (const id of state.playlistSelectedIds) {
      const info = videoInfo.get(id);
      if (info?.status === 'ready' && info.formats) {
        for (const f of info.formats) {
          if (f.height) heights.add(f.height);
        }
      }
    }
    if (heights.size === 0) {
      return [2160, 1440, 1080, 720, 480, 360];
    }
    return Array.from(heights).sort((a, b) => b - a);
  }

  function renderQualityTiles() {
    if (!qualityTilesEl) return;
    if (!state.playlist?.items?.length) {
      qualityTilesEl.innerHTML = '<div class="empty-state" style="grid-column:1/-1;padding:12px;">Load a playlist to see quality options.</div>';
      return;
    }

    const ceilings = getAvailableCeilings();
    if (selectedContainer !== 'audio' && !ceilings.includes(selectedCeilingHeight)) {
      selectedCeilingHeight = ceilings[0];
    }

    qualityTilesEl.innerHTML = '';
    ceilings.forEach((h, idx) => {
      const tile = document.createElement('button');
      tile.type = 'button';
      tile.role = 'radio';
      const isSelected = selectedContainer === 'audio' ? idx === 0 : h === selectedCeilingHeight;
      tile.setAttribute('aria-checked', String(isSelected));
      tile.className = `quality-tile ${isSelected ? 'selected' : ''}`;
      tile.tabIndex = isSelected ? 0 : -1;

      const totals = totalSizeForSelected(state.playlistSelectedIds, h, selectedContainer);
      const label = selectedContainer === 'audio' ? 'Best Audio' : `${h}p`;
      let sub = '0 selected';
      if (state.playlistSelectedIds.size > 0) {
        const sizeStr = totals.totalBytes > 0 ? `≈ ${formatBytes(totals.totalBytes)} total` : 'Size pending';
        const extra = totals.loadingCount > 0 ? ` + ${totals.loadingCount} loading` : (totals.pendingCount > 0 ? ' (partial)' : '');
        sub = `${sizeStr}${extra}`;
      }

      tile.innerHTML = `
        <span class="quality-tile-label">${escapeHtml(label)}</span>
        <span class="quality-tile-sub">${escapeHtml(sub)}</span>
      `;
      tile.addEventListener('click', () => {
        if (selectedContainer !== 'audio') selectedCeilingHeight = h;
        scheduleUiUpdate();
      });
      tile.addEventListener('keydown', (e) => {
        const buttons = Array.from(qualityTilesEl.querySelectorAll('.quality-tile'));
        const cur = buttons.indexOf(tile);
        let next = -1;
        if (e.key === 'ArrowRight' || e.key === 'ArrowDown') next = (cur + 1) % buttons.length;
        else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') next = (cur - 1 + buttons.length) % buttons.length;
        else if (e.key === ' ') {
          e.preventDefault();
          tile.click();
          return;
        }
        if (next >= 0) {
          e.preventDefault();
          buttons[next].focus();
          buttons[next].click();
        }
      });
      qualityTilesEl.appendChild(tile);
    });
  }

  function renderSummaryLine() {
    if (!summaryLineEl) return;
    const count = state.playlistSelectedIds.size;
    if (!state.playlist?.items?.length) {
      summaryLineEl.textContent = 'Load a playlist to see quality options and size estimate.';
      summaryLineEl.classList.remove('summary-warning');
      queueBtn.disabled = true;
      return;
    }
    if (count === 0) {
      summaryLineEl.textContent = 'Select at least one video';
      summaryLineEl.classList.remove('summary-warning');
      queueBtn.disabled = true;
      return;
    }

    const totals = totalSizeForSelected(state.playlistSelectedIds, selectedCeilingHeight, selectedContainer);
    const qualLabel = selectedContainer === 'audio' ? 'Audio' : `${selectedCeilingHeight}p ${selectedContainer.toUpperCase()}`;
    const notCalc = totals.pendingCount + totals.loadingCount;
    const sizePart = totals.totalBytes > 0
      ? `≈ ${formatBytes(totals.totalBytes)}${notCalc > 0 ? ` + ${notCalc} not calculated yet` : ''}`
      : `${notCalc} not calculated yet`;
    const diskPart = freeDiskInfo.free_bytes != null
      ? ` · ${formatBytes(freeDiskInfo.free_bytes)} free${freeDiskInfo.drive_label ? ` on ${freeDiskInfo.drive_label}` : ''}`
      : '';

    const overSpace = freeDiskInfo.free_bytes != null && totals.totalBytes > freeDiskInfo.free_bytes;
    summaryLineEl.textContent = `${count} selected · ${qualLabel} · ${sizePart}${diskPart}`;
    summaryLineEl.classList.toggle('summary-warning', overSpace);
    queueBtn.disabled = overSpace;
  }

  async function processFetchQueue(token) {
    while (inFlightIds.size < MAX_CONCURRENCY && fetchQueue.length > 0) {
      if (token !== playlistToken) return;
      const videoId = fetchQueue.shift();
      const info = videoInfo.get(videoId);
      if (!info || info.status !== 'pending' || !state.playlistSelectedIds.has(videoId)) continue;

      info.status = 'loading';
      inFlightIds.add(videoId);
      scheduleUiUpdate();

      api.fetchVideoFormatsLazy(info.url, videoId)
        .then((res) => {
          if (token !== playlistToken) return;
          if (res?.status === 'ready') {
            info.status = 'ready';
            info.formats = res.formats || [];
          } else {
            info.status = 'error';
            info.error = res?.error || 'Unavailable';
          }
        })
        .catch((err) => {
          if (token !== playlistToken) return;
          info.status = 'error';
          info.error = err?.message || 'Failed to fetch formats';
        })
        .finally(() => {
          inFlightIds.delete(videoId);
          if (token === playlistToken) {
            scheduleUiUpdate();
            processFetchQueue(token);
          }
        });
    }
  }

  function enqueueLazyFetch(videoId) {
    const info = videoInfo.get(videoId);
    if (!info || info.status !== 'pending') return;
    if (!fetchQueue.includes(videoId) && !inFlightIds.has(videoId)) {
      fetchQueue.push(videoId);
      processFetchQueue(playlistToken);
    }
  }

  function setupObserver() {
    if (observer) observer.disconnect();
    observer = new IntersectionObserver((entries) => {
      for (const entry of entries) {
        if (entry.isIntersecting) {
          const id = entry.target.dataset.videoId;
          if (id && state.playlistSelectedIds.has(id)) {
            enqueueLazyFetch(id);
          }
        }
      }
    }, { root: itemsList, threshold: 0.05 });
  }

  function renderPlaylist() {
    const pl = state.playlist;
    if (!pl || !pl.items?.length) {
      summaryTitle.textContent = 'Playlist items (0)';
      itemsList.innerHTML = '<div class="empty-state">Load a playlist URL to inspect its items.</div>';
      selectAllCb.checked = false;
      estimateBtn.disabled = true;
      renderQualityTiles();
      renderSummaryLine();
      return;
    }

    const availableItems = pl.items.filter((i) => i.available !== false);
    summaryTitle.textContent = `${pl.title || 'Playlist'} (${pl.items.length} items)`;
    selectAllCb.checked =
      availableItems.length > 0 && availableItems.every((i) => state.playlistSelectedIds.has(i.id));
    estimateBtn.disabled = availableItems.length === 0;

    setupObserver();
    rowNodes.clear();
    itemsList.innerHTML = '';

    for (const item of pl.items) {
      const row = document.createElement('div');
      row.className = 'list-row playlist-lazy-row';
      row.dataset.videoId = item.id;
      const checked = state.playlistSelectedIds.has(item.id) ? 'checked' : '';
      const disabled = item.available === false ? 'disabled' : '';
      row.innerHTML = `
        <label style="display:flex;align-items:center;gap:10px;flex:1;min-width:0;cursor:pointer;">
          <input type="checkbox" data-pl-id="${escapeHtml(item.id)}" ${checked} ${disabled} />
          <div class="list-row-main">
            <div class="list-row-title">${escapeHtml(item.title)}</div>
            <div class="list-row-meta"></div>
          </div>
        </label>
      `;
      const cb = row.querySelector('input');
      const metaEl = row.querySelector('.list-row-meta');
      rowNodes.set(item.id, { row, cb, metaEl });
      updateRowMeta(item.id);

      cb?.addEventListener('change', (e) => {
        if (e.target.checked) {
          state.playlistSelectedIds.add(item.id);
          enqueueLazyFetch(item.id);
        } else {
          state.playlistSelectedIds.delete(item.id);
        }
        selectAllCb.checked =
          availableItems.length > 0 && availableItems.every((i) => state.playlistSelectedIds.has(i.id));
        scheduleUiUpdate();
      });

      itemsList.appendChild(row);
      observer.observe(row);
    }

    renderQualityTiles();
    renderSummaryLine();
  }

  loadBtn.addEventListener('click', async () => {
    const url = urlInput.value.trim();
    if (!url) {
      showToast('Please enter a playlist URL.', 'warning');
      return;
    }
    loadBtn.disabled = true;
    loadBtn.textContent = 'Loading...';
    playlistToken += 1;
    fetchQueue.length = 0;
    inFlightIds.clear();
    videoInfo.clear();

    try {
      const pl = await api.getPlaylistItems(url);
      state.playlist = pl;
      state.playlistSelectedIds = new Set(pl.items.filter((i) => i.available !== false).map((i) => i.id));
      for (const item of pl.items) {
        const itemUrl = item.url || `https://www.youtube.com/watch?v=${item.id}`;
        videoInfo.set(item.id, {
          title: item.title,
          duration: item.duration_seconds,
          url: itemUrl,
          status: item.available === false ? 'error' : 'pending',
          formats: [],
          error: item.available === false ? 'Unavailable' : null,
        });
      }

      const savePath = state.settings.default_save_path || 'C:\\';
      api.getFreeDiskSpace(savePath).then((info) => {
        if (info) freeDiskInfo = info;
        renderSummaryLine();
      }).catch(() => {});

      renderPlaylist();
      showToast(`Loaded ${pl.items.length} playlist item(s).`, 'success');
    } catch (err) {
      showToast(err?.message || 'Failed to load playlist.', 'error');
    } finally {
      loadBtn.disabled = false;
      loadBtn.textContent = 'Load playlist';
    }
  });

  selectAllCb.addEventListener('change', () => {
    if (!state.playlist?.items) return;
    if (selectAllCb.checked) {
      state.playlistSelectedIds = new Set(
        state.playlist.items.filter((i) => i.available !== false && videoInfo.get(i.id)?.status !== 'error').map((i) => i.id)
      );
    } else {
      state.playlistSelectedIds.clear();
    }
    for (const [id, nodes] of rowNodes) {
      if (nodes.cb && !nodes.cb.disabled) {
        nodes.cb.checked = state.playlistSelectedIds.has(id);
      }
    }
    scheduleUiUpdate();
  });

  containerSelect?.addEventListener('change', () => {
    selectedContainer = containerSelect.value;
    scheduleUiUpdate();
  });

  estimateBtn?.addEventListener('click', async () => {
    if (estimatingAll || !state.playlist?.items?.length) return;
    const token = playlistToken;
    estimatingAll = true;
    estimateAbort = false;
    estimateBtn.disabled = true;
    estimateStatusEl.classList.remove('hidden');
    estimateCancelBtn.classList.remove('hidden');

    const targets = Array.from(state.playlistSelectedIds).filter(
      (id) => videoInfo.get(id)?.status === 'pending'
    );
    let done = 0;
    estimateStatusEl.textContent = `0 of ${targets.length}`;

    let idx = 0;
    async function worker() {
      while (!estimateAbort && token === playlistToken && idx < targets.length) {
        const id = targets[idx++];
        const info = videoInfo.get(id);
        if (!info || info.status !== 'pending') continue;
        info.status = 'loading';
        scheduleUiUpdate();
        try {
          const res = await api.fetchVideoFormatsLazy(info.url, id);
          if (token !== playlistToken) return;
          if (res?.status === 'ready') {
            info.status = 'ready';
            info.formats = res.formats || [];
          } else {
            info.status = 'error';
            info.error = res?.error || 'Unavailable';
          }
        } catch (err) {
          if (token !== playlistToken) return;
          info.status = 'error';
          info.error = err?.message || 'Failed';
        }
        done += 1;
        estimateStatusEl.textContent = `${done} of ${targets.length}`;
        scheduleUiUpdate();
      }
    }

    await Promise.all([worker(), worker(), worker()]);
    estimatingAll = false;
    estimateBtn.disabled = false;
    estimateStatusEl.classList.add('hidden');
    estimateCancelBtn.classList.add('hidden');
    scheduleUiUpdate();
  });

  estimateCancelBtn?.addEventListener('click', () => {
    estimateAbort = true;
  });

  queueBtn.addEventListener('click', async () => {
    if (!state.playlist || state.playlistSelectedIds.size === 0) return;
    const savePath = state.settings.default_save_path;
    if (!savePath) {
      showToast('Set a default save folder in Settings first.', 'warning');
      return;
    }

    const selected = state.playlist.items.filter((i) => state.playlistSelectedIds.has(i.id));
    const isAudio = selectedContainer === 'audio';
    const plId = state.playlist.id || state.playlist.url || 'playlist';
    const plTitle = state.playlist.title || 'Playlist';

    try {
      for (const item of selected) {
        const itemUrl = item.url || `https://www.youtube.com/watch?v=${item.id}`;
        const est = sizeAt(item.id, selectedCeilingHeight, selectedContainer);
        await api.addToQueue({
          url: itemUrl,
          media_id: item.id,
          title: item.title,
          media_mode: isAudio ? 'audio' : 'video',
          format_id: isAudio ? 'bestaudio/best' : `bestvideo[height<=${selectedCeilingHeight}]+bestaudio/best[height<=${selectedCeilingHeight}]/best`,
          quality_label: isAudio ? 'Best Audio' : `${selectedCeilingHeight}p`,
          format_ext: isAudio ? 'm4a' : selectedContainer,
          ceiling_height: isAudio ? null : selectedCeilingHeight,
          container: isAudio ? null : selectedContainer,
          estimated_size: est.bytes || null,
          subtitles_enabled: state.settings.subtitles_enabled,
          subtitle_language: state.settings.subtitle_language,
          subtitle_type: state.settings.subtitle_type,
          save_path: savePath,
          playlist_id: plId,
          playlist_title: plTitle,
        });
      }
      showToast(`Queued ${selected.length} playlist item(s).`, 'success');
      navigateTo('downloads');
    } catch (err) {
      showToast(err?.message || 'Failed to queue playlist items.', 'error');
    }
  });

  renderPlaylist();
}
