// The window that makes an entry of the pool louder or quieter: its waveform as
// it will be, with what distorts in red. What is set is heard at once.

import * as backend from './backend.ts';
import { GAIN_STEP, MAX_GAIN, clampGain, fullGain, gainLabel, louder, peakDb, peaksBetween } from './gain.ts';
import { t } from './i18n.ts';
import type { PoolItem } from './types.ts';
import { columnHeights, decodePeaks } from './waveform.ts';

const WAVE_POLL_MS = 1000;

export interface GainDialog {
  open(item: PoolItem): void;
}

/** `apply` sets the gain of an entry and settles once that is done. */
export function createGainDialog(dialog: HTMLDialogElement, apply: (item: number, gain: number) => Promise<unknown>): GainDialog {
  const find = <T extends HTMLElement = HTMLElement>(selector: string): T => {
    const el = dialog.querySelector<T>(selector);
    if (el === null) throw new Error(`${selector} is missing`);
    return el;
  };
  const canvas = find<HTMLCanvasElement>('.gain-wave');
  const slider = find<HTMLInputElement>('#gain-slider');
  const field = find<HTMLInputElement>('#gain-value');
  const note = find('.gain-note');
  const peakText = find('.gain-peak');
  const full = find<HTMLButtonElement>('.gain-full');
  for (const input of [slider, field]) {
    input.min = String(-MAX_GAIN);
    input.max = String(MAX_GAIN);
    input.step = String(GAIN_STEP);
  }

  let item: PoolItem | null = null;
  let gain = 0;
  /** Of the part that plays, if the entry is cut. */
  let peaks: Uint8Array | null = null;
  let bucketMs = 25;
  /** What the app was told last, and whether it still works on that. */
  let sent = 0;
  let sending = false;

  /** Tells the app the newest value; what comes meanwhile waits, only the last of it counts. */
  async function send(id: number, wanted: () => number): Promise<void> {
    if (sending) return;
    sending = true;
    try {
      while (sent !== wanted()) {
        sent = wanted();
        await apply(id, sent);
      }
    } finally {
      sending = false;
    }
  }

  function draw(): void {
    const ratio = window.devicePixelRatio || 1;
    canvas.width = Math.max(1, Math.round(canvas.clientWidth * ratio));
    canvas.height = Math.max(1, Math.round(canvas.clientHeight * ratio));
    const context = canvas.getContext('2d');
    if (context === null || peaks === null || peaks.length === 0) return;
    const seconds = (peaks.length * bucketMs) / 1000;
    const before = columnHeights(peaks, bucketMs, 0, canvas.width / seconds, canvas.width);
    const middle = canvas.height / 2;
    const bar = (column: number, height: number): void => {
      const half = Math.max(height * middle, ratio / 2);
      context.fillRect(column, middle - half, 1, half * 2);
    };
    const style = getComputedStyle(canvas);
    const [after, over] = [style.getPropertyValue('--accent'), style.getPropertyValue('--alert')];
    before.forEach((height, column) => {
      if (height === 0) return;
      const now = louder(height, gain);
      context.fillStyle = now.over ? over : after;
      bar(column, now.height);
    });
    // As it is without any change, over it.
    context.fillStyle = style.color;
    context.globalAlpha = 0.35;
    before.forEach((height, column) => {
      if (height > 0) bar(column, height);
    });
  }

  function render(): void {
    slider.value = String(gain);
    slider.setAttribute('aria-valuetext', gainLabel(gain));
    // What is being typed stays.
    if (document.activeElement !== field) field.value = String(gain);
    const peak = peaks === null ? null : peakDb(peaks);
    const over = peak !== null && peak + gain > 0.01;
    peakText.classList.toggle('over', over);
    peakText.textContent = peak === null ? '' : t(over ? 'gainOver' : 'gainPeak', { before: gainLabel(peak), after: gainLabel(peak + gain) });
    full.disabled = peak === null;
    draw();
  }

  function set(value: number): void {
    if (item === null) return;
    gain = clampGain(value);
    render();
    void send(item.id, () => gain);
  }

  async function askWave(of: PoolItem): Promise<void> {
    while (dialog.open && item === of) {
      const wave = await backend.getPoolWaveform(of.id).catch(() => null);
      if (item !== of) return;
      if (wave?.status === 'ready') {
        bucketMs = wave.bucketMs;
        peaks = peaksBetween(decodePeaks(wave.peaks), bucketMs, of.clipStart, of.clipEnd);
        note.hidden = true;
        render();
        return;
      }
      if (wave?.status === 'none') {
        note.textContent = t('gainNoWave');
        return;
      }
      await new Promise((resolve) => window.setTimeout(resolve, WAVE_POLL_MS));
    }
  }

  slider.addEventListener('input', () => set(slider.valueAsNumber));
  field.addEventListener('input', () => {
    if (Number.isFinite(field.valueAsNumber)) set(field.valueAsNumber);
  });
  field.addEventListener('change', () => (field.value = String(gain)));
  find('.gain-down').addEventListener('click', () => set(gain - 1));
  find('.gain-up').addEventListener('click', () => set(gain + 1));
  find('.gain-reset').addEventListener('click', () => set(0));
  full.addEventListener('click', () => {
    if (peaks !== null) set(fullGain(peaks));
  });
  new ResizeObserver(() => draw()).observe(canvas);

  let kept = false;
  find('.gain-cancel').addEventListener('click', () => dialog.close());
  find<HTMLFormElement>('form').addEventListener('submit', (event) => {
    event.preventDefault();
    kept = true;
    dialog.close();
  });
  dialog.addEventListener('close', () => {
    // Left without applying it, by Escape too: as it was.
    if (item !== null && !kept) {
      gain = item.gain;
      void send(item.id, () => gain);
    }
    item = null;
    peaks = null;
  });

  return {
    open(next) {
      if (dialog.open || sending) return;
      item = next;
      gain = next.gain;
      sent = gain;
      kept = false;
      peaks = null;
      note.hidden = false;
      note.textContent = t('cutWavePending');
      find('.gain-name').textContent = next.fileName;
      dialog.showModal();
      slider.focus();
      render();
      void askWave(next);
    },
  };
}
