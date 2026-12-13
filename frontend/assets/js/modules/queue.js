import { api } from '../api.js';
import { onBackendEvent } from '../events.js';
import { emitState, formatBytes, formatSpeed, state, subscribe } from '../state.js';
import { escapeHtml } from './downloads.js';

function statusPillClass(status) {
  switch (status) {
    case 'Completed': return 'pill-success';
    case 'Downloading':
    case 'Extracting':
    case 'Processing': return 'pill-accent';
    case 'Paused':
    case 'WaitingForNetwork':
    case 'Retrying': return 'pill-warning';
    case 'NeedsAttention':
    case 'Failed':
    case 'Cancelled': return 'pill-danger';
    default: return '';
  }
}

function formatStatusLabel(job) {
  switch (job.status) {
    case 'WaitingForNetwork':
      return 'Waiting for network';
    case 'Retrying': {
      const secs = job.retry_in_secs != null ? `${job.retry_in_secs}s` : 'soon';
      const attempt = job.attempt || 1;
      const max = job.max_attempts || 6;
      return `Retrying in ${secs} (attempt ${attempt} of ${max})`;
    }
    case 'NeedsAttention':
      return 'Needs attention';
    case 'Downloading':
      return job.status_detail || 'Downloading';
    default:
      return job.status;
  }
}

export function initQueueModule({ showToast }) {
  const queueList = document.getElementById('queue-list');
  const clearBtn = document.getElementById('clear-completed-btn');
  const downloadAllBtn = document.getElementById('download-all-btn');
  const pauseAllBtn = document.getElementById('pause-all-btn');
  const navBadge = document.getElementById('nav-queue-badge');

  function upsertJob(job) {
    if (!job?.id) return;
    const idx = state.queue.findIndex((j) => j.id === job.id);
    if (idx >= 0) {
      state.queue[idx] = job;
    } else {
      state.queue.unshift(job);
    }
    emitState('queue');
  }

  const expandedPlaylistIds = new Set();
  const jobNodes = new Map();
  const folderNodes = new Map();
  let rafScheduled = false;
  let lastSubUpdateMs = 0;
  const statSpeedEl = document.getElementById('stat-total-speed');

  function formatJobSub(job) {
    const sizeStr = job.estimated_size ? formatBytes(job.estimated_size) : 'Unknown size';
    const audioBadge = job.audio_label ? ` · Audio: ${escapeHtml(job.audio_label)}` : '';
    const subBadge = job.subtitles_enabled ? ' · Subtitles' : '';
    const speedStr = job.status === 'Downloading' ? ` · ${formatSpeed(job.speed_bytes_per_sec)}` : '';
    const pathStr = job.status === 'Completed' && job.output_path ? ` · ${escapeHtml(job.output_path)}` : '';
    return `${escapeHtml(job.quality_label)} · ${escapeHtml((job.format_ext || '').toUpperCase())}${audioBadge} · ${escapeHtml(sizeStr)}${subBadge}${speedStr}${pathStr}`;
  }

  function flushProgress() {
    rafScheduled = false;
    if (document.hidden) return;

    const now = performance.now();
    const shouldUpdateSub = now - lastSubUpdateMs >= 330;
    if (shouldUpdateSub) {
      lastSubUpdateMs = now;
      if (statSpeedEl) {
        const totalActiveSpeed = state.queue
          .filter((j) => ['Downloading', 'Extracting', 'Processing'].includes(j.status))
          .reduce((acc, j) => acc + (j.speed_bytes_per_sec || 0), 0);
        statSpeedEl.textContent = formatSpeed(totalActiveSpeed);
      }
    }

    for (const [id, nodes] of jobNodes) {
      const job = state.queue.find((j) => j.id === id);
      if (!job) continue;
      const pct = Math.max(0, Math.min(100, Number(job.progress || 0)));
      nodes.bar.style.transform = `scaleX(${pct / 100})`;
      const label = formatStatusLabel(job);
      nodes.pill.textContent = `${label} (${pct.toFixed(0)}%)`;
      if (shouldUpdateSub) {
        nodes.sub.innerHTML = formatJobSub(job);
      }
    }

    for (const [playlistId, nodes] of folderNodes) {
      const jobs = state.queue.filter((j) => j.playlist_id === playlistId);
      if (jobs.length === 0) continue;
      const totalPct = jobs.reduce((acc, j) => acc + Math.max(0, Math.min(100, Number(j.progress || 0))), 0) / jobs.length;
      nodes.bar.style.transform = `scaleX(${totalPct / 100})`;
      nodes.pill.textContent = `${nodes.aggStatus} (${totalPct.toFixed(0)}%)`;
      if (shouldUpdateSub) {
        const totalSpeed = jobs.reduce((acc, j) => acc + (j.status === 'Downloading' ? (j.speed_bytes_per_sec || 0) : 0), 0);
        const speedStr = totalSpeed > 0 ? ` · ${formatSpeed(totalSpeed)}` : '';
        nodes.sub.textContent = `${jobs.length} video${jobs.length === 1 ? '' : 's'}${speedStr}`;
      }
    }
  }

  function scheduleFlush() {
    if (document.hidden || rafScheduled) return;
    rafScheduled = true;
    requestAnimationFrame(flushProgress);
  }

  async function optimisticStatus(job, nextStatus, apiCall) {
    const prevStatus = job.status;
    job.status = nextStatus;
    emitState('queue');
    try {
      await apiCall();
    } catch (err) {
      job.status = prevStatus;
      emitState('queue');
      throw err;
    }
  }

  function createJobCard(job) {
    const card = document.createElement('div');
    card.className = 'job-card';

    const pct = Math.max(0, Math.min(100, Number(job.progress || 0)));
    let errStr = '';
    if (['Failed', 'NeedsAttention', 'Retrying'].includes(job.status) && job.error_message) {
      const firstLine = String(job.error_message).split(/\r?\n/)[0].slice(0, 120);
      errStr = `
        <details class="job-error-details">
          <summary>${escapeHtml(firstLine)}</summary>
          <pre class="job-error-pre">${escapeHtml(job.error_message)}</pre>
        </details>
      `;
    }

    const thumbHtml = job.thumbnail_url
      ? `<img class="job-thumb" src="${escapeHtml(job.thumbnail_url)}" alt="" loading="lazy" />`
      : '';

    card.innerHTML = `
      <div class="job-top">
        <div class="job-top-main">
          ${thumbHtml}
          <div style="min-width:0;">
            <div class="job-title">${escapeHtml(job.title)}</div>
            <div class="job-sub">${formatJobSub(job)}</div>
          </div>
        </div>
        <span class="pill ${statusPillClass(job.status)}">${escapeHtml(formatStatusLabel(job))} (${pct.toFixed(0)}%)</span>
      </div>
      <div class="progress-track">
        <div class="progress-fill" style="transform:scaleX(${pct / 100})"></div>
      </div>
      ${errStr}
      <div class="job-actions"></div>
    `;

    jobNodes.set(job.id, {
      bar: card.querySelector('.progress-fill'),
      pill: card.querySelector('.pill'),
      sub: card.querySelector('.job-sub'),
    });

    const actionsEl = card.querySelector('.job-actions');

    if (['Downloading', 'Queued', 'Extracting', 'WaitingForNetwork', 'Retrying'].includes(job.status)) {
      actionsEl.appendChild(makeBtn('Pause', () => optimisticStatus(job, 'Paused', () => api.pauseDownload(job.id))));
    }
    if (job.status === 'Paused') {
      actionsEl.appendChild(makeBtn('Resume', () => optimisticStatus(job, 'Downloading', () => api.resumeDownload(job.id))));
    }
    if (['Failed', 'Cancelled', 'NeedsAttention'].includes(job.status)) {
      actionsEl.appendChild(makeBtn('Retry', async () => {
        await optimisticStatus(job, 'Queued', () => api.retryDownload(job.id));
      }));
    }
    if (['Queued', 'Extracting', 'Downloading', 'Paused', 'Processing', 'WaitingForNetwork', 'Retrying', 'NeedsAttention'].includes(job.status)) {
      actionsEl.appendChild(makeBtn('Cancel', () => optimisticStatus(job, 'Cancelled', () => api.cancelDownload(job.id))));
    }
    if (job.status === 'Completed' && job.output_path) {
      actionsEl.appendChild(makeBtn('Show in folder', async () => {
        await api.revealInFolder(job.output_path);
      }));
    }
    actionsEl.appendChild(makeBtn('Remove', async () => {
      if (!window.confirm('Remove this item from the queue?')) return;
      await api.removeDownload(job.id);
    }, 'btn-danger'));

    return card;
  }

  function createPlaylistFolderCard(playlistId, jobs) {
    const isExpanded = expandedPlaylistIds.has(playlistId);
    const title = jobs[0]?.playlist_title || 'Playlist';
    const totalPct = jobs.reduce((acc, j) => acc + Math.max(0, Math.min(100, Number(j.progress || 0))), 0) / jobs.length;
    const totalSpeed = jobs.reduce((acc, j) => acc + (j.status === 'Downloading' ? (j.speed_bytes_per_sec || 0) : 0), 0);

    let aggStatus = 'Completed';
    if (jobs.some((j) => ['Downloading', 'Extracting', 'Processing'].includes(j.status))) aggStatus = 'Downloading';
    else if (jobs.some((j) => j.status === 'Queued')) aggStatus = 'Queued';
    else if (jobs.some((j) => j.status === 'Paused')) aggStatus = 'Paused';
    else if (jobs.some((j) => j.status === 'Failed')) aggStatus = 'Failed';
    else if (jobs.every((j) => j.status === 'Cancelled')) aggStatus = 'Cancelled';

    const folder = document.createElement('div');
    folder.className = 'job-card playlist-folder-card';
    const speedStr = totalSpeed > 0 ? ` · ${formatSpeed(totalSpeed)}` : '';
    folder.innerHTML = `
      <div class="job-top">
        <div class="playlist-folder-title-wrap">
          <button type="button" class="btn btn-sm playlist-folder-toggle" aria-expanded="${isExpanded}" title="Toggle playlist items">${isExpanded ? '▾' : '▸'}</button>
          <div>
            <div class="job-title">${escapeHtml(title)}</div>
            <div class="job-sub">${jobs.length} video${jobs.length === 1 ? '' : 's'}${speedStr}</div>
          </div>
        </div>
        <span class="pill ${statusPillClass(aggStatus)}">${escapeHtml(aggStatus)} (${totalPct.toFixed(0)}%)</span>
      </div>
      <div class="progress-track">
        <div class="progress-fill" style="transform:scaleX(${totalPct / 100})"></div>
      </div>
      <div class="job-actions playlist-folder-actions"></div>
      <div class="playlist-folder-children" style="display:${isExpanded ? 'flex' : 'none'};"></div>
    `;

    folderNodes.set(playlistId, {
      bar: folder.querySelector('.progress-fill'),
      pill: folder.querySelector('.pill'),
      sub: folder.querySelector('.job-sub'),
      aggStatus,
    });

    const folderActionsEl = folder.querySelector('.playlist-folder-actions');
    const pausable = jobs.filter((j) => ['Downloading', 'Queued', 'Extracting'].includes(j.status));
    const resumable = jobs.filter((j) => j.status === 'Paused');
    const cancellable = jobs.filter((j) => ['Queued', 'Extracting', 'Downloading', 'Paused', 'Processing'].includes(j.status));

    if (pausable.length > 0) {
      folderActionsEl.appendChild(makeBtn('Pause', async () => {
        for (const j of pausable) await api.pauseDownload(j.id);
      }));
    }
    if (resumable.length > 0) {
      folderActionsEl.appendChild(makeBtn('Resume', async () => {
        for (const j of resumable) await api.resumeDownload(j.id);
      }));
    }
    if (cancellable.length > 0) {
      folderActionsEl.appendChild(makeBtn('Cancel', async () => {
        for (const j of cancellable) await api.cancelDownload(j.id);
      }));
    }
    folderActionsEl.appendChild(makeBtn('Remove', async () => {
      if (!window.confirm('Remove all items in this playlist from the queue?')) return;
      for (const j of jobs) await api.removeDownload(j.id);
    }, 'btn-danger'));

    const childrenEl = folder.querySelector('.playlist-folder-children');
    for (const job of jobs) {
      childrenEl.appendChild(createJobCard(job));
    }

    folder.querySelector('.playlist-folder-toggle').addEventListener('click', () => {
      if (expandedPlaylistIds.has(playlistId)) expandedPlaylistIds.delete(playlistId);
      else expandedPlaylistIds.add(playlistId);
      renderQueue();
    });

    return folder;
  }

  function renderQueue() {
    const activeStatuses = ['Queued', 'Extracting', 'Downloading', 'Processing', 'Paused', 'WaitingForNetwork', 'Retrying', 'NeedsAttention'];
    const activeCount = state.queue.filter((j) => activeStatuses.includes(j.status)).length;
    navBadge.textContent = String(activeCount);
    navBadge.classList.toggle('hidden', activeCount === 0);

    const hasRunning = state.queue.some((j) => ['Downloading', 'Extracting', 'Processing', 'Retrying'].includes(j.status));
    const hasStartable = state.queue.some((j) => ['Queued', 'Paused'].includes(j.status));
    if (downloadAllBtn) downloadAllBtn.disabled = hasRunning || !hasStartable;
    if (pauseAllBtn) pauseAllBtn.disabled = !hasRunning;

    const filtered = state.queue.filter((job) => {
      if (state.queueFilter === 'active') {
        return activeStatuses.includes(job.status);
      }
      if (state.queueFilter === 'completed') {
        return job.status === 'Completed';
      }
      if (state.queueFilter === 'cancelled_failed') {
        return ['Cancelled', 'Failed'].includes(job.status);
      }
      return true;
    });

    if (filtered.length === 0) {
      queueList.innerHTML = '<div class="empty-state">No jobs match the current filter.</div>';
      return;
    }

    queueList.innerHTML = '';
    jobNodes.clear();
    folderNodes.clear();
    const playlistGroups = new Map();
    const renderItems = [];

    for (const job of filtered) {
      if (job.playlist_id) {
        if (!playlistGroups.has(job.playlist_id)) {
          const group = [];
          playlistGroups.set(job.playlist_id, group);
          renderItems.push({ type: 'playlist', playlistId: job.playlist_id, jobs: group });
        }
        playlistGroups.get(job.playlist_id).push(job);
      } else {
        renderItems.push({ type: 'job', job });
      }
    }

    for (const entry of renderItems) {
      if (entry.type === 'playlist') {
        queueList.appendChild(createPlaylistFolderCard(entry.playlistId, entry.jobs));
      } else {
        queueList.appendChild(createJobCard(entry.job));
      }
    }
  }

  function makeBtn(label, onClick, extraClass = '') {
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = `btn btn-sm ${extraClass}`.trim();
    btn.textContent = label;
    btn.addEventListener('click', async () => {
      try {
        await onClick();
      } catch (err) {
        showToast(err?.message || `Action "${label}" failed.`, 'error');
      }
    });
    return btn;
  }

  document.querySelectorAll('[data-queue-filter]').forEach((btn) => {
    btn.addEventListener('click', () => {
      state.queueFilter = btn.dataset.queueFilter;
      document.querySelectorAll('[data-queue-filter]').forEach((b) =>
        b.classList.toggle('active', b.dataset.queueFilter === state.queueFilter)
      );
      renderQueue();
    });
  });

  if (downloadAllBtn) {
    downloadAllBtn.addEventListener('click', async () => {
      try {
        await api.startAllDownloads();
      } catch (err) {
        showToast(err?.message || 'Failed to start all downloads.', 'error');
      }
    });
  }

  if (pauseAllBtn) {
    pauseAllBtn.addEventListener('click', async () => {
      try {
        await api.pauseAllDownloads();
      } catch (err) {
        showToast(err?.message || 'Failed to pause all downloads.', 'error');
      }
    });
  }

  clearBtn.addEventListener('click', async () => {
    try {
      await api.clearCompletedDownloads();
      state.queue = state.queue.filter((j) => !['Completed', 'Cancelled'].includes(j.status));
      emitState('queue');
      showToast('Cleared completed jobs.', 'info');
    } catch (err) {
      showToast(err?.message || 'Failed to clear completed jobs.', 'error');
    }
  });

  [
    'download:queued',
    'download:started',
    'download:progress',
    'download:paused',
    'download:resumed',
    'download:processing',
    'download:completed',
    'download:failed',
    'download:cancelled',
  ].forEach((evt) => onBackendEvent(evt, upsertJob));

  onBackendEvent('download:progress-batch', (batch) => {
    if (!Array.isArray(batch) || batch.length === 0) return;
    let changed = false;
    for (const snap of batch) {
      const job = state.queue.find((j) => j.id === snap.id);
      if (!job) continue;
      job.progress = snap.progress;
      if (snap.status_detail) {
        job.status_detail = snap.status_detail;
      }
      const prevSpeed = Number(job.speed_bytes_per_sec || 0);
      const nextSpeed = Number(snap.speed_bytes_per_sec || 0);
      job.speed_bytes_per_sec = prevSpeed > 0 ? Math.round(0.3 * nextSpeed + 0.7 * prevSpeed) : nextSpeed;
      changed = true;
    }
    if (changed) {
      scheduleFlush();
    }
  });

  document.addEventListener('visibilitychange', async () => {
    if (!document.hidden) {
      try {
        const jobs = await api.getDownloadQueue();
        if (Array.isArray(jobs)) {
          state.queue = jobs;
          emitState('queue');
        }
      } catch {
        // Ignore transient refresh errors
      }
    }
  });

  onBackendEvent('download:removed', ({ id }) => {
    state.queue = state.queue.filter((j) => j.id !== id);
    emitState('queue');
  });

  onBackendEvent('queue:updated', (jobs) => {
    if (Array.isArray(jobs)) {
      state.queue = jobs;
      emitState('queue');
    }
  });

  const offlineBannerEl = document.getElementById('offline-banner');

  function renderOfflineBanner() {
    if (!offlineBannerEl) return;
    if (state.isOnline) {
      offlineBannerEl.classList.add('hidden');
      offlineBannerEl.textContent = '';
      return;
    }
    const waiting = state.offlineWaitingCount || state.queue.filter((j) => j.status === 'WaitingForNetwork').length;
    offlineBannerEl.textContent = waiting > 0
      ? `You're offline. ${waiting} download${waiting === 1 ? '' : 's'} will resume automatically.`
      : "You're offline. Downloads will resume automatically when you reconnect.";
    offlineBannerEl.classList.remove('hidden');
  }

  onBackendEvent('network:status', (payload) => {
    if (!payload) return;
    state.isOnline = Boolean(payload.online);
    state.offlineWaitingCount = Number(payload.waiting_count || 0);
    renderOfflineBanner();
  });

  window.addEventListener('offline', () => {
    state.isOnline = false;
    renderOfflineBanner();
  });
  window.addEventListener('online', () => {
    state.isOnline = true;
    renderOfflineBanner();
  });

  subscribe('queue', renderQueue);
  renderQueue();
  renderOfflineBanner();
}
