import { api } from '../api.js';
import { formatDuration, state } from '../state.js';
import { escapeHtml } from './downloads.js';
import { navigateTo } from '../navigation.js';

export function initPlaylistsModule({ showToast }) {
  const urlInput = document.getElementById('playlist-url-input');
  const loadBtn = document.getElementById('load-playlist-btn');
  const selectAllCb = document.getElementById('playlist-select-all');
  const summaryTitle = document.getElementById('playlist-summary-title');
  const qualitySelect = document.getElementById('playlist-quality-select');
  const queueBtn = document.getElementById('queue-playlist-btn');
  const itemsList = document.getElementById('playlist-items-list');

  function renderPlaylist() {
    const pl = state.playlist;
    if (!pl || !pl.items?.length) {
      summaryTitle.textContent = 'Playlist items (0)';
      itemsList.innerHTML = '<div class="empty-state">Load a playlist URL to inspect its items.</div>';
      selectAllCb.checked = false;
      queueBtn.disabled = true;
      return;
    }

    const availableItems = pl.items.filter((i) => i.available !== false);
    summaryTitle.textContent = `${pl.title || 'Playlist'} (${pl.items.length} items)`;
    selectAllCb.checked =
      availableItems.length > 0 && availableItems.every((i) => state.playlistSelectedIds.has(i.id));
    queueBtn.disabled = state.playlistSelectedIds.size === 0;

    itemsList.innerHTML = '';
    for (const item of pl.items) {
      const row = document.createElement('div');
      row.className = 'list-row';
      const checked = state.playlistSelectedIds.has(item.id) ? 'checked' : '';
      const disabled = item.available === false ? 'disabled' : '';
      row.innerHTML = `
        <label style="display:flex;align-items:center;gap:10px;flex:1;min-width:0;cursor:pointer;">
          <input type="checkbox" data-pl-id="${escapeHtml(item.id)}" ${checked} ${disabled} />
          <div class="list-row-main">
            <div class="list-row-title">${escapeHtml(item.title)}</div>
            <div class="list-row-meta">
              ${item.available === false ? '<span style="color:var(--danger);">Unavailable</span>' : `Duration: ${formatDuration(item.duration_seconds)}`}
            </div>
          </div>
        </label>
      `;
      row.querySelector('input')?.addEventListener('change', (e) => {
        if (e.target.checked) state.playlistSelectedIds.add(item.id);
        else state.playlistSelectedIds.delete(item.id);
        renderPlaylist();
      });
      itemsList.appendChild(row);
    }
  }

  loadBtn.addEventListener('click', async () => {
    const url = urlInput.value.trim();
    if (!url) {
      showToast('Please enter a playlist URL.', 'warning');
      return;
    }
    loadBtn.disabled = true;
    loadBtn.textContent = 'Loading...';
    try {
      const pl = await api.getPlaylistItems(url);
      state.playlist = pl;
      state.playlistSelectedIds = new Set(pl.items.filter((i) => i.available !== false).map((i) => i.id));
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
        state.playlist.items.filter((i) => i.available !== false).map((i) => i.id)
      );
    } else {
      state.playlistSelectedIds.clear();
    }
    renderPlaylist();
  });

  queueBtn.addEventListener('click', async () => {
    if (!state.playlist || state.playlistSelectedIds.size === 0) return;
    const selectedItems = state.playlist.items.filter((i) => state.playlistSelectedIds.has(i.id));
    queueBtn.disabled = true;
    try {
      const jobs = await api.queuePlaylist({
        items: selectedItems,
        quality_preset: qualitySelect.value,
        save_path: state.settings.default_save_path,
      });
      showToast(`Queued ${jobs.length} playlist item(s).`, 'success');
      navigateTo('downloads');
    } catch (err) {
      showToast(err?.message || 'Failed to queue playlist items.', 'error');
    } finally {
      queueBtn.disabled = false;
    }
  });

  renderPlaylist();
}
