// The window for cutting an entry of the pool: a band with the waveform and a
// ruler, like the clips on the timeline, with a handle at each end.

import * as backend from './backend.ts';
import { cutValues, formatCut, moveEdge, nearestEdge, type Cut, type CutEdge } from './cut.ts';
import { parseTime } from './format.ts';
import { t } from './i18n.ts';
import {
  clampScale,
  fitScale,
  formatTick,
  layoutWidth,
  tickSpacing,
  ticksBetween,
  timeToX,
  xToTime,
  zoomAt,
  type Layout,
} from './timeline.ts';
import type { PoolItem } from './types.ts';
import { columnHeights, decodePeaks } from './waveform.ts';

/** Free room beside the band, so that a handle at its end can be grabbed. */
const PAD_PX = 14;
const ZOOM_STEP = 2;
const WAVE_POLL_MS = 1000;
/** Arrow keys move an edge this far, in seconds; with Shift finer. */
const KEY_STEP = 1;
const KEY_STEP_FINE = 0.1;

export interface CutDialog {
  open(item: PoolItem): void;
}

export function createCutDialog(dialog: HTMLDialogElement, apply: (item: number, start: number | null, end: number | null) => void): CutDialog {
  const find = <T extends HTMLElement = HTMLElement>(selector: string): T => {
    const el = dialog.querySelector<T>(selector);
    if (el === null) throw new Error(`${selector} is missing`);
    return el;
  };
  const scroller = find('.cut-scroll');
  const track = find('.cut-track');
  const canvas = find<HTMLCanvasElement>('.cut-wave');
  const ruler = find('.cut-ruler');
  const kept = find('.cut-kept');
  const note = find('.cut-note');
  const length = find('.cut-length');
  const handles: Record<CutEdge, HTMLElement> = { start: find('.cut-handle.start'), end: find('.cut-handle.end') };
  const fields: Record<CutEdge, HTMLInputElement> = { start: find<HTMLInputElement>('#cut-from'), end: find<HTMLInputElement>('#cut-to') };
  const zoomOut = find<HTMLButtonElement>('.cut-zoom-out');
  const zoomIn = find<HTMLButtonElement>('.cut-zoom-in');
  const zoomFit = find<HTMLButtonElement>('.cut-zoom-fit');

  let item: PoolItem | null = null;
  let duration = 0;
  let cut: Cut = { start: 0, end: 0 };
  /** Pixels per second; null shows everything. */
  let zoom: number | null = null;
  let peaks: Uint8Array | null = null;
  let bucketMs = 25;
  let drag: { edge: CutEdge; pointerId: number } | null = null;

  const fit = (): number => fitScale({ start: 0, end: duration }, scroller.clientWidth, PAD_PX);
  const layout = (): Layout => ({ range: { start: 0, end: duration }, scale: zoom === null ? fit() : clampScale(zoom, fit()), pad: PAD_PX });

  function draw(): void {
    if (item === null || scroller.clientWidth === 0) return;
    const at = layout();
    track.style.width = `${layoutWidth(at)}px`;
    const from = timeToX(cut.start, at);
    const to = timeToX(cut.end, at);
    kept.style.left = `${from}px`;
    kept.style.width = `${Math.max(to - from, 1)}px`;
    for (const edge of ['start', 'end'] as const) {
      const handle = handles[edge];
      handle.style.left = `${edge === 'start' ? from : to}px`;
      handle.setAttribute('aria-valuemin', '0');
      handle.setAttribute('aria-valuemax', String(duration));
      handle.setAttribute('aria-valuenow', String(cut[edge]));
      handle.setAttribute('aria-valuetext', formatCut(cut[edge]));
      // What is being typed stays.
      if (document.activeElement !== fields[edge]) fields[edge].value = formatCut(cut[edge]);
    }
    length.textContent = t('cutLength', { length: formatCut(cut.end - cut.start), whole: formatCut(duration) });
    zoomOut.disabled = zoom === null;
    zoomIn.disabled = clampScale(at.scale * ZOOM_STEP, fit()) <= at.scale;
    zoomFit.setAttribute('aria-pressed', String(zoom === null));
    drawView(at);
  }

  /** Waveform and ruler, only for the part in view: zoomed in, a film is far wider than a canvas may be. */
  function drawView(at: Layout): void {
    const left = scroller.scrollLeft;
    const width = scroller.clientWidth;
    const spacing = tickSpacing(at.scale);
    ruler.replaceChildren(
      ...ticksBetween(at, left - 80, left + width + 80, spacing).map((tick) => {
        const el = document.createElement('span');
        el.className = tick.major ? 'cut-tick major' : 'cut-tick';
        el.style.left = `${tick.x}px`;
        if (tick.major) el.textContent = formatTick(tick.time, spacing.major);
        return el;
      }),
    );
    const ratio = window.devicePixelRatio || 1;
    canvas.style.left = `${left}px`;
    canvas.style.width = `${width}px`;
    canvas.width = Math.max(1, Math.round(width * ratio));
    canvas.height = Math.max(1, Math.round(canvas.clientHeight * ratio));
    const context = canvas.getContext('2d');
    if (context === null || peaks === null) return;
    // Before the start of the band there is nothing to draw.
    const lead = Math.max(0, Math.round((PAD_PX - left) * ratio));
    const heights = columnHeights(peaks, bucketMs, xToTime(left + lead / ratio, at), at.scale * ratio, canvas.width - lead);
    context.fillStyle = getComputedStyle(canvas).color;
    const middle = canvas.height / 2;
    heights.forEach((height, column) => {
      if (height === 0) return;
      const half = Math.max(height * middle * 0.92, ratio / 2);
      context.fillRect(lead + column, middle - half, 1, half * 2);
    });
  }

  async function askWave(of: PoolItem): Promise<void> {
    while (dialog.open && item === of) {
      const wave = await backend.getPoolWaveform(of.id).catch(() => null);
      if (item !== of) return;
      if (wave?.status === 'ready') {
        peaks = decodePeaks(wave.peaks);
        bucketMs = wave.bucketMs;
        note.hidden = true;
        draw();
        return;
      }
      if (wave?.status === 'none') {
        note.textContent = t('cutNoWave');
        return;
      }
      await new Promise((resolve) => window.setTimeout(resolve, WAVE_POLL_MS));
    }
  }

  function setEdge(edge: CutEdge, time: number): void {
    cut = moveEdge(cut, edge, time, duration);
    fields[edge].setCustomValidity('');
    draw();
  }

  function setZoom(factor: number, anchor = scroller.clientWidth / 2): void {
    const next = zoomAt(layout(), factor, anchor, scroller.scrollLeft, fit());
    zoom = next.scale <= fit() ? null : next.scale;
    draw();
    scroller.scrollLeft = next.scrollLeft;
    draw();
  }

  const timeAt = (clientX: number): number => xToTime(clientX - track.getBoundingClientRect().left, layout());

  function beginDrag(edge: CutEdge, event: PointerEvent): void {
    event.preventDefault();
    drag = { edge, pointerId: event.pointerId };
    handles[edge].setPointerCapture(event.pointerId);
    handles[edge].focus();
  }
  for (const edge of ['start', 'end'] as const) {
    const handle = handles[edge];
    handle.addEventListener('pointerdown', (event) => {
      if (event.button !== 0) return;
      event.stopPropagation();
      beginDrag(edge, event);
    });
    handle.addEventListener('pointermove', (event) => {
      if (drag?.pointerId === event.pointerId) setEdge(drag.edge, timeAt(event.clientX));
    });
    for (const end of ['pointerup', 'pointercancel'] as const) handle.addEventListener(end, () => (drag = null));
    handle.addEventListener('keydown', (event) => {
      const step = event.shiftKey ? KEY_STEP_FINE : KEY_STEP;
      const to = { ArrowLeft: cut[edge] - step, ArrowDown: cut[edge] - step, ArrowRight: cut[edge] + step, ArrowUp: cut[edge] + step, Home: 0, End: duration }[event.key];
      if (to === undefined) return;
      event.preventDefault();
      setEdge(edge, to);
    });
    fields[edge].addEventListener('input', () => fields[edge].setCustomValidity(''));
    fields[edge].addEventListener('change', () => void readField(edge));
  }
  // A press beside the handles brings the nearer one there. A finger scrolls the band instead.
  track.addEventListener('pointerdown', (event) => {
    if (event.button !== 0 || event.pointerType === 'touch') return;
    const time = timeAt(event.clientX);
    const edge = nearestEdge(cut, time);
    setEdge(edge, time);
    beginDrag(edge, event);
  });

  /** Takes over what was typed; false if it is no time. Empty means that side is not cut. */
  function readField(edge: CutEdge): boolean {
    const field = fields[edge];
    // The field shows tenths; left as it is, the exact time stays.
    if (field.value === formatCut(cut[edge])) return true;
    const time = field.value.trim() === '' ? (edge === 'start' ? 0 : duration) : parseTime(field.value);
    if (time === null) {
      field.setCustomValidity(t('clipUnreadable'));
      field.reportValidity();
      return false;
    }
    setEdge(edge, time);
    field.value = formatCut(cut[edge]);
    return true;
  }

  zoomOut.addEventListener('click', () => setZoom(1 / ZOOM_STEP));
  zoomIn.addEventListener('click', () => setZoom(ZOOM_STEP));
  zoomFit.addEventListener('click', () => {
    zoom = null;
    draw();
  });
  scroller.addEventListener('scroll', () => drawView(layout()));
  scroller.addEventListener(
    'wheel',
    (event) => {
      if (!event.ctrlKey) return;
      event.preventDefault();
      setZoom(event.deltaY < 0 ? 1.25 : 0.8, event.clientX - scroller.getBoundingClientRect().left);
    },
    { passive: false },
  );
  new ResizeObserver(() => draw()).observe(scroller);
  find('.cut-reset').addEventListener('click', () => {
    cut = { start: 0, end: duration };
    for (const field of Object.values(fields)) field.setCustomValidity('');
    draw();
  });
  find('.cut-cancel').addEventListener('click', () => dialog.close());
  find<HTMLFormElement>('form').addEventListener('submit', (event) => {
    event.preventDefault();
    if (item === null || !readField('start') || !readField('end')) return;
    const { start, end } = cutValues(cut, duration);
    apply(item.id, start, end);
    dialog.close();
  });
  dialog.addEventListener('close', () => {
    item = null;
    drag = null;
    peaks = null;
  });

  return {
    open(next) {
      if (dialog.open || next.duration === null || next.duration <= 0) return;
      item = next;
      duration = next.duration;
      cut = { start: next.clipStart ?? 0, end: Math.min(next.clipEnd ?? duration, duration) };
      zoom = null;
      peaks = null;
      note.hidden = false;
      note.textContent = t('cutWavePending');
      find('.cut-name').textContent = next.fileName;
      for (const field of Object.values(fields)) field.setCustomValidity('');
      dialog.showModal();
      handles.start.focus();
      draw();
      void askWave(next);
    },
  };
}
