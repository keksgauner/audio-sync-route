// Pure timeline maths: time <-> pixel conversion, tick spacing, the visible
// range, clamping and formatting of start positions. No DOM and no Tauri
// imports, so Node can run this file directly in the tests.
//
// Times are seconds unless a name ends in `Ms`. A scale is pixels per second.

import { decimalSeparator } from './i18n.ts';

/** A span of time shown on the timeline. */
export interface TimeRange {
  start: number;
  end: number;
}

/**
 * How time maps to pixels on the lanes. `pad` is free room, in pixels, before
 * the start and after the end of the range. It is a fixed number of pixels so
 * that it does not grow into a long empty stretch when zooming in.
 */
export interface Layout {
  range: TimeRange;
  scale: number;
  pad: number;
}

/** A clip on a lane: where it starts on the timeline and how long it is. */
export interface ClipSpan {
  start: number;
  duration: number;
}

/** Closest zoom: 20 px per 100 ms, so offsets of a few ms can be seen. */
export const MAX_SCALE = 200;
/** Length shown while nothing is loaded. */
export const EMPTY_SECONDS = 60;
/** A start position further away than this is never offered, whatever the files. */
const FALLBACK_LIMIT_MS = 3_600_000;

export function msToSeconds(ms: number): number {
  return ms / 1000;
}

/** Whole milliseconds; the backend takes offsets in ms. */
export function secondsToMs(seconds: number): number {
  return Math.round(seconds * 1000) + 0;
}

/**
 * The time span the timeline shows: from zero (or the earliest clip start, if
 * a clip starts before zero) to the latest clip end.
 */
export function visibleRange(clips: ClipSpan[]): TimeRange {
  let start = 0;
  let end = 0;
  for (const clip of clips) {
    if (!Number.isFinite(clip.start) || !Number.isFinite(clip.duration) || clip.duration <= 0) continue;
    start = Math.min(start, clip.start);
    end = Math.max(end, clip.start + clip.duration);
  }
  if (end <= start) end = start + EMPTY_SECONDS;
  return { start, end };
}

export function rangeSeconds(range: TimeRange): number {
  return range.end - range.start;
}

/** Scale at which the whole range, with `pad` pixels on either side, fits into `widthPx`. */
export function fitScale(range: TimeRange, widthPx: number, pad: number = 0): number {
  const seconds = rangeSeconds(range);
  const room = widthPx - 2 * pad;
  if (seconds <= 0 || room <= 0) return 1;
  return room / seconds;
}

/** Width of the lanes in pixels, padding included. */
export function layoutWidth(layout: Layout): number {
  return rangeSeconds(layout.range) * layout.scale + 2 * layout.pad;
}

/**
 * Keeps a scale between "everything fits" and the closest zoom. If even the
 * fitting scale is closer than the maximum (a very short file), fitting wins.
 */
export function clampScale(scale: number, fit: number): number {
  if (!Number.isFinite(scale)) return fit;
  return Math.max(fit, Math.min(scale, Math.max(fit, MAX_SCALE)));
}

export function timeToX(time: number, layout: Layout): number {
  return layout.pad + (time - layout.range.start) * layout.scale;
}

export function xToTime(x: number, layout: Layout): number {
  return layout.range.start + (x - layout.pad) / layout.scale;
}

/** Position and length of a clip in pixels. */
export function clipBox(clip: ClipSpan, layout: Layout): { left: number; width: number } {
  return { left: timeToX(clip.start, layout), width: Math.max(0, clip.duration) * layout.scale };
}

export interface TickSpacing {
  /** Seconds between labelled ticks. */
  major: number;
  /** Seconds between the small ticks; divides `major` evenly. */
  minor: number;
}

// Labelled step and how many small steps it is divided into.
const TICK_STEPS: ReadonlyArray<readonly [number, number]> = [
  [0.5, 5],
  [1, 5],
  [2, 4],
  [5, 5],
  [10, 5],
  [15, 3],
  [30, 3],
  [60, 6],
  [120, 4],
  [300, 5],
  [600, 5],
  [900, 3],
  [1800, 6],
  [3600, 6],
  [7200, 4],
  [14400, 4],
  [43200, 6],
  [86400, 6],
];

/** The finest tick spacing whose labels are at least `minLabelPx` apart. */
export function tickSpacing(scale: number, minLabelPx: number = 64): TickSpacing {
  const [major, parts] = TICK_STEPS.find(([step]) => step * scale >= minLabelPx) ?? TICK_STEPS[TICK_STEPS.length - 1];
  return { major, minor: major / parts };
}

export interface Tick {
  time: number;
  x: number;
  major: boolean;
}

/**
 * The ticks between two pixel positions of the timeline. Only this window is
 * computed: zoomed in, a film is far more than a million pixels wide.
 */
export function ticksBetween(layout: Layout, fromX: number, toX: number, spacing: TickSpacing): Tick[] {
  const parts = Math.round(spacing.major / spacing.minor);
  const from = Math.max(layout.range.start, xToTime(fromX, layout));
  const to = Math.min(layout.range.end, xToTime(toX, layout));
  const first = Math.ceil(from / spacing.minor - 1e-9);
  const last = Math.floor(to / spacing.minor + 1e-9);
  const ticks: Tick[] = [];
  // Counting whole steps avoids the drift of adding 0.1 again and again.
  for (let step = first; step <= last && ticks.length < 2000; step++) {
    const time = Math.round(step * spacing.minor * 1e6) / 1e6 + 0;
    ticks.push({ time, x: timeToX(time, layout), major: step % parts === 0 });
  }
  return ticks;
}

function clock(totalSeconds: number): string {
  const h = Math.floor(totalSeconds / 3600);
  const m = Math.floor((totalSeconds % 3600) / 60);
  const s = String(totalSeconds % 60).padStart(2, '0');
  return h > 0 ? `${h}:${String(m).padStart(2, '0')}:${s}` : `${m}:${s}`;
}

/** Label of a ruler tick: "1:30:00", "2:05", and "0:01,5" ("0:01.5" in English) when ticks are closer than a second. */
export function formatTick(time: number, major: number): string {
  const sign = time < -1e-9 ? '−' : '';
  const tenths = Math.round(Math.abs(time) * 10);
  const whole = Math.floor(tenths / 10);
  const fraction = major < 1 ? `${decimalSeparator()}${tenths % 10}` : '';
  return `${sign}${clock(whole)}${fraction}`;
}

/**
 * Zooms by `factor` so that the time under `anchorX` stays where it is.
 * `anchorX` is measured from the left edge of the visible part of the lanes.
 */
export function zoomAt(
  layout: Layout,
  factor: number,
  anchorX: number,
  scrollLeft: number,
  fit: number,
): { scale: number; scrollLeft: number } {
  const scale = clampScale(layout.scale * factor, fit);
  const anchored = xToTime(scrollLeft + anchorX, layout);
  return { scale, scrollLeft: Math.max(0, timeToX(anchored, { ...layout, scale }) - anchorX) };
}

/**
 * The part of the lanes in view, as fractions of their whole width: where the
 * window on the overview strip begins and how wide it is.
 */
export function overviewWindow(scrollLeft: number, viewWidth: number, totalWidth: number): { left: number; width: number } {
  if (totalWidth <= 0 || viewWidth <= 0 || viewWidth >= totalWidth) return { left: 0, width: 1 };
  const width = viewWidth / totalWidth;
  return { left: Math.min(Math.max(scrollLeft / totalWidth, 0), 1 - width), width };
}

/** Scroll position at which the window on the overview strip begins at the fraction `left`. */
export function overviewScroll(left: number, viewWidth: number, totalWidth: number): number {
  const farthest = Math.max(0, totalWidth - viewWidth);
  if (!Number.isFinite(left)) return 0;
  return Math.min(Math.max(left * totalWidth, 0), farthest);
}

/**
 * Scroll position that keeps the playhead in view during playback. Leaves the
 * position alone while the playhead is visible and turns a page otherwise,
 * putting the playhead a tenth of the width in from the left.
 */
export function followScroll(playheadX: number, scrollLeft: number, viewWidth: number): number {
  if (viewWidth <= 0) return scrollLeft;
  if (playheadX >= scrollLeft && playheadX <= scrollLeft + viewWidth) return scrollLeft;
  return Math.max(0, playheadX - viewWidth * 0.1);
}

/**
 * How far a start position may be moved in either direction: as far as the
 * longest file is long, so a clip always still touches the others.
 */
export function startLimitMs(durations: ReadonlyArray<number | null>): number {
  const longest = Math.max(0, ...durations.map((duration) => (duration !== null && Number.isFinite(duration) ? duration : 0)));
  return longest > 0 ? Math.ceil(longest * 1000) : FALLBACK_LIMIT_MS;
}

/** A start position as whole milliseconds within ±`limitMs`. */
export function clampStartMs(ms: number, limitMs: number): number {
  if (!Number.isFinite(ms)) return 0;
  return Math.max(-limitMs, Math.min(limitMs, Math.round(ms))) + 0;
}

/** Start position of a clip that was dragged `deltaPx` away from `originMs`. */
export function draggedStartMs(originMs: number, deltaPx: number, scale: number, limitMs: number): number {
  return clampStartMs(originMs + (deltaPx / scale) * 1000, limitMs);
}

/** Readout of a start position: "0,120 s", "−1,500 s"; with a point in English. */
export function formatStart(ms: number): string {
  const rounded = Math.round(ms) + 0;
  const sign = rounded < 0 ? '−' : '';
  return `${sign}${(Math.abs(rounded) / 1000).toFixed(3).replace('.', decimalSeparator())} s`;
}

/** Value of the start input (seconds, three decimals, as a number input wants it). */
export function startInputValue(ms: number): string {
  return ((Math.round(ms) + 0) / 1000).toFixed(3);
}
