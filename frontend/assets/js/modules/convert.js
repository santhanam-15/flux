import { api } from '../api.js';
import { onBackendEvent } from '../events.js';
import { state } from '../state.js';

export function initConvertModule({ showToast }) {
  const inputPathEl = document.getElementById('convert-input-path');
  const browseBtn = document.getElementById('convert-browse-btn');
  const outputFormatEl = document.getElementById('convert-output-format');
  const presetEl = document.getElementById('convert-preset');
  const crfSlider = document.getElementById('convert-crf-slider');
  const crfValEl = document.getElementById('convert-crf-value');
  const keepOriginalEl = document.getElementById('convert-keep-original');
  const startBtn = document.getElementById('convert-start-btn');
  const cancelBtn = document.getElementById('convert-cancel-btn');

  const progressBox = document.getElementById('convert-progress-box');
  const statusLabel = document.getElementById('convert-status-label');
  const percentLabel = document.getElementById('convert-percent-label');
  const progressFill = document.getElementById('convert-progress-fill');
  const errorBox = document.getElementById('convert-error-box');
  const errorSummary = document.getElementById('convert-error-summary');
  const errorPre = document.getElementById('convert-error-pre');

  crfSlider.addEventListener('input', () => {
    crfValEl.textContent = crfSlider.value;
  });

  browseBtn.addEventListener('click', async () => {
    try {
      const selected = await api.browseFile();
      if (selected) inputPathEl.value = selected;
    } catch (err) {
      showToast(err?.message || 'File picker failed.', 'error');
    }
  });

  startBtn.addEventListener('click', async () => {
    const inputPath = inputPathEl.value.trim();
    if (!inputPath) {
      showToast('Select an input file first.', 'warning');
      return;
    }
    startBtn.disabled = true;
    cancelBtn.classList.remove('hidden');
    progressBox.classList.remove('hidden');
    if (errorBox) errorBox.classList.add('hidden');
    statusLabel.textContent = 'Starting FFmpeg conversion...';
    percentLabel.textContent = '0%';
    progressFill.style.transform = 'scaleX(0)';

    try {
      const id = await api.convertMedia({
        input_path: inputPath,
        output_format: outputFormatEl.value,
        preset: presetEl.value,
        crf: Number(crfSlider.value),
        keep_original: keepOriginalEl.checked,
      });
      state.activeConversionId = id;
    } catch (err) {
      showToast(err?.message || 'Conversion failed to start.', 'error');
      startBtn.disabled = false;
      cancelBtn.classList.add('hidden');
    }
  });

  cancelBtn.addEventListener('click', async () => {
    if (!state.activeConversionId) return;
    try {
      await api.cancelConversion(state.activeConversionId);
      statusLabel.textContent = 'Conversion cancelled.';
      showToast('Conversion cancelled.', 'warning');
    } catch (err) {
      showToast(err?.message || 'Cancel failed.', 'error');
    } finally {
      state.activeConversionId = null;
      startBtn.disabled = false;
      cancelBtn.classList.add('hidden');
    }
  });

  onBackendEvent('conversion:progress', (payload) => {
    const pct = Math.max(0, Math.min(100, Number(payload?.percent || 0)));
    statusLabel.textContent = 'Converting...';
    percentLabel.textContent = `${pct.toFixed(0)}%`;
    progressFill.style.transform = `scaleX(${pct / 100})`;
  });

  onBackendEvent('conversion:completed', (payload) => {
    state.activeConversionId = null;
    startBtn.disabled = false;
    cancelBtn.classList.add('hidden');
    statusLabel.textContent = `Completed: ${payload?.output_path || ''}`;
    percentLabel.textContent = '100%';
    progressFill.style.transform = 'scaleX(1)';
    showToast('Media conversion completed.', 'success');
  });

  onBackendEvent('conversion:failed', (payload) => {
    state.activeConversionId = null;
    startBtn.disabled = false;
    cancelBtn.classList.add('hidden');
    const msg = payload?.message || 'FFmpeg error';
    statusLabel.textContent = `Failed: ${String(msg).split(/\r?\n/)[0].slice(0, 100)}`;
    if (errorBox && errorSummary && errorPre) {
      errorSummary.textContent = String(msg).split(/\r?\n/)[0].slice(0, 120);
      errorPre.textContent = msg;
      errorBox.classList.remove('hidden');
    }
    showToast(msg, 'error');
  });
}
