import { api } from '../api.js';
import { onBackendEvent } from '../events.js';
import { formatBytes, state } from '../state.js';
import { escapeHtml } from './downloads.js';

export function initLibraryModule({ showToast }) {
  const listEl = document.getElementById('library-list');
  const refreshBtn = document.getElementById('refresh-library-btn');

  function renderLibrary() {
    if (!state.library || state.library.length === 0) {
      listEl.innerHTML = '<div class="empty-state">No completed downloads in library yet.</div>';
      return;
    }

    listEl.innerHTML = '';
    for (const entry of state.library) {
      const row = document.createElement('div');
      row.className = 'list-row';
      const missingBadge = entry.exists === false
        ? '<span class="pill pill-danger">File missing</span>'
        : `<button class="btn btn-sm" type="button">Show in folder</button>`;

      row.innerHTML = `
        <div class="list-row-main">
          <div class="list-row-title">${escapeHtml(entry.title)}</div>
          <div class="list-row-meta">${escapeHtml(entry.format)} · ${formatBytes(entry.file_size)} · ${escapeHtml(entry.file_path)}</div>
        </div>
        <div class="input-row">${missingBadge}</div>
      `;

      const openBtn = row.querySelector('button');
      if (openBtn) {
        openBtn.addEventListener('click', async () => {
          try {
            await api.revealInFolder(entry.file_path);
          } catch (err) {
            showToast(err?.message || 'Could not open folder.', 'error');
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
      showToast(err?.message || 'Failed to load library.', 'error');
    }
  }

  refreshBtn.addEventListener('click', refreshLibrary);
  onBackendEvent('download:completed', refreshLibrary);

  renderLibrary();
  return { refreshLibrary };
}
