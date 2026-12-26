// How much louder or quieter an entry of the pool plays, in dB. No DOM here,
// so the tests can run it.

import { locale } from './i18n.ts';
import { shown } from './waveform.ts';

/** An entry plays louder or quieter by at most this many dB; the app holds to the same. */
export const MAX_GAIN = 24;
export const GAIN_STEP = 0.5;

export function gainFactor(db: number): number {
  return 10 ** (db / 20);
}

export function clampGain(db: number): number {
  return Number.isFinite(db) ? Math.min(Math.max(db, -MAX_GAIN), MAX_GAIN) : 0;
}

/** "+3 dB", "−4.5 dB", "0 dB". */
export function gainLabel(db: number): string {
  const text = new Intl.NumberFormat(locale(), { maximumFractionDigits: 1 }).format(Math.abs(db));
  return `${text === '0' ? '' : db > 0 ? '+' : '−'}${text} dB`;
}

/** The peaks between two times, in seconds; null leaves that side open. */
export function peaksBetween(peaks: Uint8Array, bucketMs: number, start: number | null, end: number | null): Uint8Array {
  const at = (seconds: number): number => Math.round((seconds * 1000) / bucketMs);
  return peaks.subarray(start === null ? 0 : at(start), end === null ? peaks.length : at(end));
}

/** The loudest place in dB below full level; null if there is no sound. */
export function peakDb(peaks: Uint8Array): number | null {
  const peak = peaks.reduce((most, value) => Math.max(most, value), 0);
  return peak === 0 ? null : 20 * Math.log10(peak / 255);
}

/** The most an entry can be made louder by before its loudest place distorts. */
export function fullGain(peaks: Uint8Array): number {
  const peak = peakDb(peaks);
  // Without `|| 0` full level would give a negative zero.
  return peak === null ? 0 : clampGain(Math.floor(-peak / GAIN_STEP) * GAIN_STEP) || 0;
}

/** Height of a column of the waveform, 0 to 1, once it is louder by `db`; `over` if it distorts. */
export function louder(height: number, db: number): { height: number; over: boolean } {
  // The heights are roots of the level, see `shown`.
  const level = height * height * gainFactor(db);
  return { height: shown(level), over: level > 1.001 };
}
