// How far each output is from the main one, in four ways to choose from. Green
// dots are in sync, blue ones play too early, red ones too late. Plus is later
// than the main output, minus earlier.

import { t } from './i18n.ts';
import { formatMs } from './format.ts';
import type { PlayerState } from './types.ts';

/** The trace goes back this far, in ms. */
export const TRACE_MS = 12_000;
/** Without a measurement for this long, as when the connection broke off, nothing is known. */
export const STALE_MS = 2000;
/** Within this many ms of where it should be, nobody hears a difference. */
export const IN_SYNC_MS = 20;
/** What the edges of the scale can stand for, in ms. */
const SCALES = [50, 100, 250, 500, 1000, 2500, 5000, 10_000, 30_000, 60_000];

/** The ways to draw it; the first one is shown until another is chosen. */
export const SYNC_VIEWS = ['both', 'pendulum', 'course', 'line'] as const;
export type SyncView = (typeof SYNC_VIEWS)[number];

/** Whether it plays when it should, a set delay included. */
export type Tone = 'good' | 'early' | 'late';

/** One measurement; `value` is null where nothing could be measured. */
export interface Sample { at: number; value: number | null; tone: Tone }

export function syncView(text: string | null): SyncView {
  return SYNC_VIEWS.find((view) => view === text) ?? SYNC_VIEWS[0];
}

/** `driftMs` is positive if the output is ahead of where it should be. */
export function toneOf(driftMs: number | null): Tone {
  if (driftMs === null || Math.abs(driftMs) <= IN_SYNC_MS) return 'good';
  return driftMs > 0 ? 'early' : 'late';
}

/**
 * How much later than the main output it is heard, in ms. `driftMs` counts the
 * other way round: it is positive if the output is ahead of where it should be.
 */
export function lagOf(offsetMs: number, driftMs: number | null): number | null {
  return driftMs === null ? null : offsetMs - driftMs;
}

/** The smallest scale that holds all of `values`, with a little room at the edge. */
export function scaleFor(values: readonly number[]): number {
  const most = values.reduce((max, value) => Math.max(max, Math.abs(value)), 0) * 1.1;
  return SCALES.find((scale) => scale >= most) ?? Math.ceil(most / 60_000) * 60_000;
}

/** `trace` with `sample` added and without what is too old to be shown. */
export function withSample(trace: readonly Sample[], sample: Sample): Sample[] {
  return [...trace.filter((old) => sample.at - old.at <= TRACE_MS), sample];
}

const VIEW_KEY = 'audiosyncroute.syncView';

function stored(): string | null {
  try {
    return localStorage.getItem(VIEW_KEY);
  } catch {
    return null;
  }
}

function store(view: SyncView): void {
  try {
    localStorage.setItem(VIEW_KEY, view);
  } catch {
    // Not being able to remember the choice is no reason to fail.
  }
}

interface Row {
  root: HTMLElement;
  badge: HTMLElement;
  name: HTMLElement;
  status: HTMLElement;
  canvas: HTMLCanvasElement;
  trace: Sample[];
  /** What it plays; another title begins a new trace. */
  source: string | null;
  offset: number;
  /** Where the pendulum is drawn; it swings to the last value. */
  shown: number;
}

const newest = (row: Row): Sample | undefined => row.trace[row.trace.length - 1];

export interface SyncGraph {
  /** Takes a new measurement. */
  add(state: PlayerState, now: number): void;
  /** Shows the names and words as they are now. */
  render(state: PlayerState, nameOf: (index: number) => string): void;
}

/** How high each way is drawn, in pixels. */
const HEIGHTS: Record<SyncView, number> = { both: 150, pendulum: 130, course: 130, line: 26 };
/** Room for the words below the drawing. */
const FOOT = 18;
/** How far the pendulum swings to either side, in radians. */
const SWING = 0.8;

/** Everything one drawing needs. `scale` is what the edges stand for, in ms. */
interface Scene {
  context: CanvasRenderingContext2D;
  color: (name: string) => string;
  row: Row;
  scale: number;
  now: number;
}

const TONE_COLORS: Record<Tone, string> = { good: '--ok', early: '--accent', late: '--alert' };

function dot({ context, color }: Scene, x: number, y: number, radius: number, tone: Tone | null, alpha = 1): void {
  context.globalAlpha = alpha;
  context.fillStyle = color(tone === null ? '--muted' : TONE_COLORS[tone]);
  context.beginPath();
  context.arc(x, y, radius, 0, Math.PI * 2);
  context.fill();
  context.globalAlpha = 1;
}

function line({ context, color }: Scene, from: [number, number], to: [number, number], name: string, width = 1, dashed = false): void {
  context.strokeStyle = color(name);
  context.lineWidth = width;
  context.setLineDash(dashed ? [3, 3] : []);
  context.beginPath();
  context.moveTo(...from);
  context.lineTo(...to);
  context.stroke();
  context.setLineDash([]);
}

function words({ context, color }: Scene, text: string, x: number, y: number, align: CanvasTextAlign): void {
  context.fillStyle = color('--muted');
  context.textAlign = align;
  context.fillText(text, x, y);
}

function band({ context, color }: Scene, x: number, y: number, width: number, height: number): void {
  context.globalAlpha = 0.14;
  context.fillStyle = color('--ok');
  context.fillRect(x, y, width, height);
  context.globalAlpha = 1;
}

/** The colour of what is measured now; null while nothing is. */
function toneNow({ row, now }: Scene): Tone | null {
  const last = newest(row);
  return last === undefined || last.value === null || now - last.at > STALE_MS ? null : last.tone;
}

/** Every measurement but the newest, with its age from 0 (now) to 1 (forgotten). */
function past({ row, now }: Scene): { value: number; tone: Tone; age: number }[] {
  return row.trace.slice(0, -1).flatMap(({ at, value, tone }) =>
    value === null ? [] : [{ value, tone, age: Math.min(1, Math.max(0, (now - at) / TRACE_MS)) }],
  );
}

/** From left (earlier) to right (later); the trace hangs below, or lies on the line. */
function drawAcross(scene: Scene, width: number, height: number, flat: boolean, labelled: boolean): void {
  const { row, scale } = scene;
  const middle = width / 2;
  const bottom = labelled ? height - FOOT : height;
  const x = (value: number): number => middle + (value / scale) * (middle - 12);
  const left = Math.max(0, x(row.offset - IN_SYNC_MS));
  band(scene, left, 0, Math.min(width, x(row.offset + IN_SYNC_MS)) - left, bottom);
  if (flat) line(scene, [x(-scale), bottom / 2], [x(scale), bottom / 2], '--border');
  else for (const part of [-1, -0.5, 0.5, 1]) line(scene, [x(part * scale), 0], [x(part * scale), bottom], '--border');
  line(scene, [middle, 0], [middle, bottom], '--text', 2);
  if (row.offset !== 0) line(scene, [x(row.offset), 0], [x(row.offset), bottom], '--muted', 1.5, true);

  for (const { value, tone, age } of past(scene)) {
    // On the line only the last seconds: more would lie on top of each other.
    if (flat) dot(scene, x(value), bottom / 2, 4, tone, Math.max(0, 0.5 - age));
    else dot(scene, x(value), 26 + age * (bottom - 31), 3.5, tone, 1 - age * 0.75);
  }
  dot(scene, x(row.shown), flat ? bottom / 2 : 11, 9, toneNow(scene));
  if (!labelled) return;
  words(scene, `−${formatMs(scale)}`, 2, height, 'left');
  words(scene, '0', middle, height, 'center');
  words(scene, `+${formatMs(scale)}`, width - 2, height, 'right');
}

/** From the past at the left to now at the right; later is up. */
function drawCourse(scene: Scene, from: number, width: number, height: number): void {
  const { row, scale, context } = scene;
  const bottom = height - FOOT;
  const middle = bottom / 2;
  const y = (value: number): number => middle - (value / scale) * (middle - 10);
  const marks = [`+${formatMs(scale)}`, '0', `−${formatMs(scale)}`];
  const start = from + Math.max(...marks.map((mark) => context.measureText(mark).width)) + 8;
  const end = width - 12;
  const top = Math.max(0, y(row.offset + IN_SYNC_MS));
  band(scene, start, top, width - start, Math.min(bottom, y(row.offset - IN_SYNC_MS)) - top);
  for (const part of [-1, -0.5, 0.5, 1]) line(scene, [start, y(part * scale)], [width, y(part * scale)], '--border');
  line(scene, [start, middle], [width, middle], '--text', 2);
  if (row.offset !== 0) line(scene, [start, y(row.offset)], [width, y(row.offset)], '--muted', 1.5, true);
  for (const { value, tone, age } of past(scene)) dot(scene, end - age * (end - start - 4), y(value), 3.5, tone);
  dot(scene, end, y(row.shown), 8, toneNow(scene));
  marks.forEach((mark, index) => words(scene, mark, start - 6, y(scale * (1 - index)) + 6, 'right'));
  words(scene, t('syncAgo', { seconds: TRACE_MS / 1000 }), start, height, 'left');
  words(scene, t('syncNow'), width, height, 'right');
}

/** A real pendulum: hanging straight down it is in sync. */
function drawSwing(scene: Scene, width: number, height: number): void {
  const { row, scale, context, color } = scene;
  const middle = width / 2;
  const length = Math.min(height - FOOT - 18, (middle - 12) / Math.sin(SWING));
  const angle = (value: number): number => Math.max(-1, Math.min(1, value / scale)) * SWING;
  const place = (value: number): [number, number] => [middle + length * Math.sin(angle(value)), 5 + length * Math.cos(angle(value))];
  const arc = (least: number, most: number, name: string): void => {
    context.strokeStyle = color(name);
    context.lineWidth = 4;
    context.beginPath();
    context.arc(middle, 5, length, Math.PI / 2 - angle(most), Math.PI / 2 - angle(least));
    context.stroke();
  };
  arc(-scale, scale, '--border');
  arc(row.offset - IN_SYNC_MS, row.offset + IN_SYNC_MS, '--ok');
  line(scene, [middle, 5], [middle, 5 + length], '--border', 1, true);
  for (const { value, tone, age } of past(scene)) if (age < 0.25) dot(scene, ...place(value), 3.5, tone, 0.6 - age * 2);
  line(scene, [middle, 5], place(row.shown), '--muted', 2);
  dot(scene, middle, 5, 3.5, null);
  dot(scene, ...place(row.shown), 10, toneNow(scene));
  words(scene, `− ${t('syncEarlier')}`, 0, height, 'left');
  words(scene, `${t('syncLater')} +`, width, height, 'right');
}

export function createSyncGraph(panel: HTMLElement, list: HTMLElement, choice: HTMLSelectElement): SyncGraph {
  const rows = new Map<number, Row>();
  const still = window.matchMedia('(prefers-reduced-motion: reduce)');
  let view = syncView(stored());
  let playing = false;
  let frame = 0;

  function rowOf(index: number): Row {
    const known = rows.get(index);
    if (known) return known;
    const root = document.createElement('li');
    root.className = 'sync-row';
    const head = document.createElement('div');
    head.className = 'sync-head';
    const badge = document.createElement('span');
    badge.className = `badge n${index + 1}`;
    badge.textContent = String(index + 1);
    const name = document.createElement('span');
    name.className = 'pool-name';
    const status = document.createElement('span');
    status.className = 'sync-status';
    head.append(badge, name, status);
    const canvas = document.createElement('canvas');
    canvas.className = 'sync-canvas';
    canvas.setAttribute('aria-hidden', 'true');
    root.append(head, canvas);
    const row: Row = { root, badge, name, status, canvas, trace: [], source: null, offset: 0, shown: 0 };
    rows.set(index, row);
    return row;
  }

  /** The smallest scale that holds what `row` shows. */
  function scaleOf(row: Row): number {
    return scaleFor([...row.trace.flatMap(({ value }) => (value === null ? [] : [value])), row.offset]);
  }

  function draw(row: Row, now: number, scale: number, labelled: boolean): void {
    const { canvas } = row;
    const width = canvas.clientWidth;
    if (width === 0) return;
    const height = HEIGHTS[view] + (view === 'line' && labelled ? FOOT : 0);
    if (canvas.style.height !== `${height}px`) canvas.style.height = `${height}px`;
    const ratio = window.devicePixelRatio || 1;
    const [across, down] = [Math.round(width * ratio), Math.round(height * ratio)];
    if (canvas.width !== across) canvas.width = across;
    if (canvas.height !== down) canvas.height = down;
    const context = canvas.getContext('2d');
    if (context === null) return;
    context.setTransform(ratio, 0, 0, ratio, 0, 0);
    context.clearRect(0, 0, width, height);
    context.font = '11px system-ui, sans-serif';
    context.textBaseline = 'bottom';
    const style = getComputedStyle(canvas);
    const scene: Scene = { context, color: (name) => style.getPropertyValue(name).trim(), row, scale, now };
    if (view === 'pendulum') drawAcross(scene, width, height, false, true);
    else if (view === 'line') drawAcross(scene, width, height, true, labelled);
    else if (view === 'course') drawCourse(scene, 0, width, height);
    else {
      const swing = Math.min(210, width * 0.4);
      drawSwing(scene, swing, height);
      drawCourse(scene, swing + 14, width, height);
    }
  }

  function step(row: Row): void {
    const wanted = newest(row)?.value ?? row.offset;
    row.shown = still.matches ? wanted : row.shown + (wanted - row.shown) * 0.12;
  }

  function tell(row: Row, tone: Tone | null, text: string): void {
    if (row.status.textContent !== text) row.status.textContent = text;
    row.status.dataset.tone = tone ?? '';
  }

  function animate(): void {
    frame = 0;
    if (panel.hidden || document.hidden) return;
    // What stands still needs no drawing; its trace would run away otherwise.
    const now = performance.now();
    const shown = [...rows].sort(([a], [b]) => a - b).map(([, row]) => row);
    // Lines below each other are compared, so they share one scale.
    const shared = view === 'line' ? Math.max(...shown.map(scaleOf)) : null;
    shown.forEach((row, place) => {
      if (playing && now - (newest(row)?.at ?? now) > STALE_MS) tell(row, null, t('syncWaiting'));
      step(row);
      draw(row, playing ? now : (newest(row)?.at ?? now), shared ?? scaleOf(row), place === shown.length - 1);
    });
    if (playing && !still.matches) frame = requestAnimationFrame(animate);
  }

  choice.value = view;
  list.dataset.view = view;
  choice.addEventListener('change', () => {
    view = syncView(choice.value);
    list.dataset.view = view;
    store(view);
    if (frame === 0) frame = requestAnimationFrame(animate);
  });

  return {
    add(state, now) {
      playing = state.playing;
      state.slots.forEach((slot, index) => {
        if (index === state.master || slot.path === null) {
          rows.get(index)?.root.remove();
          rows.delete(index);
          return;
        }
        const row = rowOf(index);
        if (row.source !== slot.path) {
          row.trace = [];
          row.source = slot.path;
          row.shown = slot.offsetMs;
        }
        row.offset = slot.offsetMs;
        const value = lagOf(slot.offsetMs, slot.driftMs);
        // While paused the trace stays as it was.
        if (state.playing) row.trace = withSample(row.trace, { at: now, value, tone: toneOf(slot.driftMs) });
      });
      for (const index of rows.keys()) {
        if (index < state.slots.length) continue;
        rows.get(index)?.root.remove();
        rows.delete(index);
      }
    },
    render(state, nameOf) {
      panel.hidden = rows.size === 0;
      const order = [...rows].sort(([a], [b]) => a - b);
      order.forEach(([index, row], place) => {
        if (list.children[place] !== row.root) list.insertBefore(row.root, list.children[place] ?? null);
        const name = nameOf(index);
        if (row.name.textContent !== name) row.name.textContent = name;
        const slot = state.slots[index];
        const lag = lagOf(slot.offsetMs, slot.driftMs);
        const tone = lag === null ? null : toneOf(slot.driftMs);
        const word = tone === 'good' ? (slot.offsetMs === 0 ? 'syncGood' : 'syncAsSet') : tone === 'early' ? 'syncEarly' : 'syncLate';
        const text =
          lag === null
            ? t(state.playing ? 'syncWaiting' : 'syncPaused')
            : `${lag > 0 ? '+' : ''}${formatMs(Math.round(lag))} · ${t(word)}`;
        tell(row, tone, text);
      });
      if (frame === 0) frame = requestAnimationFrame(animate);
    },
  };
}
