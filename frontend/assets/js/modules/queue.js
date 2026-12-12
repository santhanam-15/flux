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
    case 'Paused': return 'pill-warning';
    case 'Failed':
    case 'Cancelled': return 'pill-danger';
    default: return '';
  }
}

export function initQueueModule({ showToast }) {
  const queueList = document.getElementById('queue-list');
  const clearBtn = document.getElementById('clear-completed-btn');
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

  function renderQueue() {
    const activeCount = state.queue.filter((j) =>
      ['Queued', 'Extracting', 'Downloading', 'Paused', 'Processing'].includes(j.status)
    ).length;
    navBadge.textContent = String(activeCount);
    navBadge.classList.toggle('hidden', activeCount === 0);

    const filtered = state.queue.filter((job) => {
      if (state.queueFilter === 'active') {
        return ['Queued', 'Extracting', 'Downloading', 'Paused', 'Processing'].includes(job.status);
      }
      if (state.queueFilter === 'done') {
        return ['Completed', 'Failed', 'Cancelled'].includes(job.status);
      }
      return true;
    });

    if (filtered.length === 0) {
      queueList.innerHTML = '<div class="empty-state">No jobs match the current filter.</div>';
      return;
    }

    queueList.innerHTML = '';
    for (const job of filtered) {
      const card = document.createElement('div');
      card.className = 'job-card';

      const pct = Math.max(0, Math.min(100, Number(job.progress || 0)));
      const sizeStr = job.estimated_size ? formatBytes(job.estimated_size) : 'Unknown size';
      const subBadge = job.subtitles_enabled ? ' · Subtitles' : '';
      const speedStr = job.status === 'Downloading' ? ` · ${formatSpeed(job.speed_bytes_per_sec)}` : '';
      const pathStr = job.status === 'Completed' && job.output_path ? ` · ${escapeHtml(job.output_path)}` : '';
      const errStr = job.status === 'Failed' && job.error_message ? `<div class="muted" style="color:var(--danger);font-size:11.5px;">${escapeHtml(job.error_message)}</div>` : '';

      card.innerHTML = `
        <div class="job-top">
          <div>
            <div class="job-title">${escapeHtml(job.title)}</div>
            <div class="job-sub">${escapeHtml(job.quality_label)} · ${escapeHtml((job.format_ext || '').toUpperCase())} · ${escapeHtml(sizeStr)}${subBadge}${speedStr}${pathStr}</div>
          </div>
          <span class="pill ${statusPillClass(job.status)}">${escapeHtml(job.status)} (${pct.toFixed(0)}%)</span>
        </div>
        <div class="progress-track">
          <div class="progress-fill" style="width:${pct}%"></div>
        </div>
        ${errStr}
        <div class="job-actions"></div>
      `;

      const actionsEl = card.querySelector('.job-actions');

      if (['Downloading', 'Queued', 'Extracting'].includes(job.status)) {
        actionsEl.appendChild(makeBtn('Pause', async () => {
          await api.pauseDownload(job.id);
        }));
      }
      if (job.status === 'Paused') {
        actionsEl.appendChild(makeBtn('Resume', async () => {
          await api.resumeDownload(job.id);
        }));
      }
      if (['Failed', 'Cancelled'].includes(job.status)) {
        actionsEl.appendChild(makeBtn('Retry', async () => {
          await api.retryDownload(job.id);
        }));
      }
      if (['Queued', 'Extracting', 'Downloading', 'Paused', 'Processing'].includes(job.status)) {
        actionsEl.appendChild(makeBtn('Cancel', async () => {
          await api.cancelDownload(job.id);
        }));
      }
      if (job.status === 'Completed' && job.output_path) {
        actionsEl.appendChild(makeBtn('Show in folder', async () => {
          await api.revealInFolder(job.output_path);
        }));
      }
      actionsEl.appendChild(makeBtn('Remove', async () => {
        await api.removeDownload(job.id);
      }, 'btn-danger'));

      queueList.appendChild(card);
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

  subscribe('queue', renderQueue);
  renderQueue();
}
