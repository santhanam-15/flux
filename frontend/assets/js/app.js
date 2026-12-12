import { api } from './api.js';
import { initEventBridge } from './events.js';
import { initNavigation } from './navigation.js';
import { emitState, state } from './state.js';
import { initDownloadsModule } from './modules/downloads.js';
import { initQueueModule } from './modules/queue.js';
import { initPlaylistsModule } from './modules/playlists.js';
import { initLibraryModule } from './modules/library.js';
import { initConvertModule } from './modules/convert.js';
import { initSettingsModule } from './modules/settings.js';

function showToast(message, type = 'info') {
  const container = document.getElementById('toast-container');
  const toast = document.createElement('div');
  toast.className = `toast ${type}`;
  toast.textContent = message;
  container.appendChild(toast);
  setTimeout(() => {
    toast.remove();
  }, 3800);
}

function applyTheme(theme) {
  const resolved = theme === 'light' ? 'light' : 'dark';
  state.theme = resolved;
  document.documentElement.setAttribute('data-theme', resolved);
  const btn = document.getElementById('theme-toggle-btn');
  if (btn) btn.textContent = resolved === 'dark' ? 'Dark' : 'Light';
}

async function bootstrap() {
  initNavigation();
  await initEventBridge();

  const ctx = { showToast };
  initDownloadsModule(ctx);
  initQueueModule(ctx);
  initPlaylistsModule(ctx);
  const libraryMod = initLibraryModule(ctx);
  initConvertModule(ctx);
  const settingsMod = initSettingsModule(ctx);

  // Global keyboard shortcut: Ctrl + L focuses URL input
  document.addEventListener('keydown', (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'l') {
      e.preventDefault();
      document.querySelector('[data-nav="downloads"]')?.click();
      const input = document.getElementById('media-url-input');
      input?.focus();
      input?.select();
    }
  });

  // Theme toggle
  const themeBtn = document.getElementById('theme-toggle-btn');
  themeBtn.addEventListener('click', async () => {
    const next = state.theme === 'dark' ? 'light' : 'dark';
    applyTheme(next);
    state.settings.theme = next;
    await api.updateSettings(state.settings).catch(() => {});
  });

  // Load initial backend state
  try {
    const settings = await api.getSettings();
    state.settings = { ...state.settings, ...settings };
    applyTheme(state.settings.theme || 'dark');
    emitState('settings');
  } catch {
    applyTheme('dark');
  }

  try {
    state.queue = await api.getDownloadQueue();
    emitState('queue');
  } catch {
    state.queue = [];
  }

  await libraryMod.refreshLibrary();
  await settingsMod.refreshEngineStatus();
}

document.addEventListener('DOMContentLoaded', bootstrap);
