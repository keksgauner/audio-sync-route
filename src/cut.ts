// The maths of cutting an entry of the pool. No DOM, so that Node can run it in the tests.

import { formatTime } from './format.ts';
import { decimalSeparator } from './i18n.ts';

/** What is left of an entry, in seconds. */
export interface Cut {
  start: number;
  end: number;
}

export type CutEdge = keyof Cut;

/** At least this much is left, in seconds. */
export const MIN_CUT = 0.1;

/** Moves one edge to `time`, to a tenth of a second, without passing the other edge or the ends. */
export function moveEdge(cut: Cut, edge: CutEdge, time: number, duration: number): Cut {
  const rounded = Math.round(time * 10) / 10;
  if (edge === 'start') return { ...cut, start: Math.max(0, Math.min(rounded, cut.end - MIN_CUT)) };
  // The very end is no round number; close to it means all of it.
  return { ...cut, end: rounded > duration - MIN_CUT ? duration : Math.max(rounded, cut.start + MIN_CUT) };
}

/** What the app is told: null for a side that is not cut. */
export function cutValues(cut: Cut, duration: number): { start: number | null; end: number | null } {
  return { start: cut.start > 0 ? cut.start : null, end: cut.end < duration ? cut.end : null };
}

/** The edge closer to `time`. */
export function nearestEdge(cut: Cut, time: number): CutEdge {
  return Math.abs(time - cut.start) <= Math.abs(time - cut.end) ? 'start' : 'end';
}

/** A time with tenths where there are any: "1:23", "1:23,5". */
export function formatCut(seconds: number): string {
  const tenths = Math.round(seconds * 10);
  const rest = tenths % 10;
  return `${formatTime(Math.floor(tenths / 10))}${rest === 0 ? '' : `${decimalSeparator()}${rest}`}`;
}
