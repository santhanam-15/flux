import { api } from '../api.js';
import { onBackendEvent } from '../events.js';
import { formatBytes, state } from '../state.js';
import { escapeHtml } from './downloads.js';

export function initLibraryModule({ showToast }) {
  const listEl = document.getElementById('library-list');
  const refreshBtn = document.getElementById('refresh-library-btn');
  const clearBtn = document.getElementById('clear-library-btn');

  function renderLibrary() {
    if (!state.library || state.library.length === 0) {
      listEl.innerHTML = '<div class="empty-state">No completed downloads in history yet.</div>';
      return;
    }

    listEl.innerHTML = '';
    for (const entry of state.library) {
      const row = document.createElement('div');
      row.className = 'list-row library-row';
      const thumbHtml = entry.thumbnail_url
        ? `<img class="library-thumb" src="${escapeHtml(entry.thumbnail_url)}" alt="" />`
        : `<div class="library-thumb library-thumb-placeholder">▶</div>`;

      const actionHtml = entry.exists === false
        ? `<span class="pill pill-danger">File missing</span>${
            entry.url
              ? `<button class="btn btn-sm btn-primary library-redownload-btn" type="button">Re-download</button>`
              : ''
          }`
        : `<button class="btn btn-sm library-open-btn" type="button" title="Open in folder" aria-label="Open in folder">📁</button>`;

      row.innerHTML = `
        ${thumbHtml}
        <div class="list-row-main">
          <div class="list-row-title">${escapeHtml(entry.title)}</div>
          <div class="list-row-meta">${escapeHtml(entry.format)} · ${formatBytes(entry.file_size)} · ${escapeHtml(entry.file_path)}</div>
        </div>
        <div class="input-row" style="gap:6px;">${actionHtml}</div>
      `;

      const openBtn = row.querySelector('.library-open-btn');
      if (openBtn) {
        openBtn.addEventListener('click', async () => {
          try {
            await api.revealInFolder(entry.file_path);
          } catch (err) {
            showToast(err?.message || 'Could not open folder.', 'error');
          }
        });
      }

      const redownloadBtn = row.querySelector('.library-redownload-btn');
      if (redownloadBtn) {
        redownloadBtn.addEventListener('click', async () => {
          try {
            const savePath = entry.save_path || state.settings.default_save_path;
            await api.addToQueue({
              url: entry.url,
              media_id: null,
              title: entry.title,
              media_mode: 'video',
              format_id: entry.format_id || 'bestvideo+bestaudio/best',
              quality_label: entry.quality_label || 'Best',
              format_ext: entry.format_ext || (entry.format || 'mp4').toLowerCase(),
              estimated_size: entry.file_size || null,
              subtitles_enabled: false,
              subtitle_mode: 'off',
              subtitle_language: state.settings.subtitle_language || 'en',
              subtitle_type: state.settings.subtitle_type || 'both',
              save_path: savePath,
              playlist_id: null,
              playlist_title: null,
              thumbnail_url: entry.thumbnail_url || null,
            });
            showToast('Added to download queue.', 'info');
          } catch (err) {
            showToast(err?.message || 'Could not re-download.', 'error');
          }
        });
      }
      listEl.appendChild(row);
    }
  }

  async function refreshLibrary() {
    try {
      state.library = await api.getLibrary();
      renderLibrary();
    } catch (err) {
      showToast(err?.message || 'Failed to load history.', 'error');
    }
  }

  refreshBtn.addEventListener('click', refreshLibrary);
  if (clearBtn) {
    clearBtn.addEventListener('click', async () => {
      try {
        await api.clearLibrary();
        state.library = [];
        renderLibrary();
        showToast('History cleared.', 'info');
      } catch (err) {
        showToast(err?.message || 'Failed to clear history.', 'error');
      }
    });
  }
  onBackendEvent('download:completed', refreshLibrary);

  renderLibrary();
  return { refreshLibrary };
}
