// Keeping this device's own playback in step with the app: reading the app's
// clock over the network and deciding how to steer the audio element. No DOM
// and no Tauri imports, so Node can run this file directly in the tests.

/** One answer of the app's clock. Times are `performance.now()` in ms, the position is in seconds. */
export interface ClockSample {
  sentAt: number;
  receivedAt: number;
  position: number;
  playing: boolean;
  /** Seconds the position moves in one second. */
  speed: number;
}

/** Answers kept for the estimate. */
export const MAX_SAMPLES = 10;
/** Of those, the ones that came back fastest are averaged. */
const BEST_SAMPLES = 3;
/** A clock that is this far from where it was expected has jumped: someone sought. */
const JUMP_S = 0.15;

/** Bigger gaps than this are closed by jumping, smaller ones by playing a little faster or slower. */
export const SEEK_ABOVE_S = 0.12;
/** Within this the playback is left alone; steering all the time would be heard. */
export const DEAD_BAND_S = 0.006;
/** A gap is closed over about this long. */
const CORRECT_OVER_S = 2;
/** Never faster or slower than this share; more would be heard as a change of pitch. */
export const MAX_RATE_CHANGE = 0.03;

function roundTrip(sample: ClockSample): number {
  return sample.receivedAt - sample.sentAt;
}

/**
 * What one answer says about the clock: the app's position minus this
 * device's time as it counts at the app's speed, in seconds. The answer is taken to have been written half
 * way between asking and receiving.
 */
function offsetOf(sample: ClockSample): number {
  return sample.position - (sample.speed * (sample.sentAt + sample.receivedAt)) / 2000;
}

/**
 * The app's position minus this device's time in seconds, from the answers
 * that came back fastest: those were held up least on the way. Only
 * meaningful while playing. `null` without answers.
 */
export function clockOffset(samples: readonly ClockSample[]): number | null {
  if (samples.length === 0) return null;
  const best = [...samples].sort((a, b) => roundTrip(a) - roundTrip(b)).slice(0, BEST_SAMPLES);
  return best.reduce((sum, sample) => sum + offsetOf(sample), 0) / best.length;
}

/**
 * Adds an answer to the ones kept. They start afresh when playback started or
 * stopped or its speed changed, or when the position is not where the clock so far puts it:
 * someone sought, and the old answers say nothing about the new place.
 */
export function addSample(samples: readonly ClockSample[], sample: ClockSample): ClockSample[] {
  const last = samples[samples.length - 1];
  if (!last || last.playing !== sample.playing || last.speed !== sample.speed) return [sample];
  const expected = sample.playing ? clockOffset(samples) : null;
  const moved = sample.playing
    ? expected !== null && Math.abs(offsetOf(sample) - expected) > sample.speed * Math.max(JUMP_S, roundTrip(sample) / 1000)
    : sample.position !== last.position;
  if (moved) return [sample];
  return [...samples, sample].slice(-MAX_SAMPLES);
}

/** The app's position at `now` (`performance.now()`), in seconds. `null` without answers. */
export function positionAt(samples: readonly ClockSample[], now: number): number | null {
  const last = samples[samples.length - 1];
  if (!last) return null;
  // Paused, the position stands; the last answer names it.
  if (!last.playing) return last.position;
  const offset = clockOffset(samples);
  return offset === null ? null : offset + (last.speed * now) / 1000;
}

/**
 * Where in the sound file this device should be. `offsetMs` is the start of
 * the output on the timeline. `deviceMs` is how late this device sounds (its
 * own delay, as with Bluetooth headphones): it plays that much ahead.
 */
export function listenTarget(position: number, offsetMs: number, deviceMs: number): number {
  return position - offsetMs / 1000 + deviceMs / 1000;
}

export type Steer = { kind: 'seek' } | { kind: 'rate'; rate: number };

/**
 * How to close `drift`: real seconds this device is ahead (positive) or behind
 * (negative), while everything plays at `speed`.
 */
export function steer(drift: number, speed = 1): Steer {
  if (!Number.isFinite(drift) || Math.abs(drift) > SEEK_ABOVE_S) return { kind: 'seek' };
  if (Math.abs(drift) <= DEAD_BAND_S) return { kind: 'rate', rate: speed };
  const change = Math.min(Math.max(-drift / CORRECT_OVER_S, -MAX_RATE_CHANGE), MAX_RATE_CHANGE);
  return { kind: 'rate', rate: speed * (1 + change) };
}

/** Longest lead a jump is given. */
const MAX_SEEK_LEAD_S = 2;

/**
 * A jump takes a moment, so it aims a little ahead. After each jump the lead
 * is brought closer to what was needed: `drift` is what was left of the gap.
 */
export function nextSeekLead(lead: number, drift: number): number {
  if (!Number.isFinite(drift)) return lead;
  return Math.min(Math.max(lead - drift, 0), MAX_SEEK_LEAD_S);
}

/** The delay of this device as typed, in ms; anything that is no sensible number is 0. */
export function parseDelay(text: string): number {
  const value = Number(text.trim().replace(',', '.'));
  if (!Number.isFinite(value)) return 0;
  return Math.min(Math.max(Math.round(value), -5000), 5000);
}

/** A short rising melody as a WAV file (mono, 16 bit), to hear whether a device works. */
export function testMelody(rate = 22_050): Uint8Array<ArrayBuffer> {
  const notes = [261.63, 329.63, 392.0];
  const step = 0.24;
  const ring = 0.9;
  const count = Math.round(((notes.length - 1) * step + ring) * rate);
  const bytes = new Uint8Array(44 + count * 2);
  const view = new DataView(bytes.buffer);
  const text = (at: number, value: string): void => {
    for (let i = 0; i < value.length; i++) bytes[at + i] = value.charCodeAt(i);
  };
  text(0, 'RIFF');
  view.setUint32(4, 36 + count * 2, true);
  text(8, 'WAVEfmt ');
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, rate, true);
  view.setUint32(28, rate * 2, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  text(36, 'data');
  view.setUint32(40, count * 2, true);
  for (let i = 0; i < count; i++) {
    let sample = 0;
    for (const [index, frequency] of notes.entries()) {
      // Each note swells in gently and dies away, as at the computer.
      const time = i / rate - index * step;
      if (time < 0 || time > ring) continue;
      sample += Math.min(1, time * 40) * Math.exp(-4 * time) * Math.sin(2 * Math.PI * frequency * time);
    }
    view.setInt16(44 + i * 2, Math.round(Math.max(-1, Math.min(1, sample * 0.3)) * 32_767), true);
  }
  return bytes;
}

/** The volume a text holds, 0 to 100; 100 for anything that is none. */
export function parseVolume(text: string): number {
  const value = text.trim() === '' ? Number.NaN : Number(text);
  return Number.isFinite(value) ? Math.round(Math.min(Math.max(value, 0), 100)) : 100;
}

/**
 * How loud the element plays, 0 to 1: this device's own volume on top of the
 * linked output's, both in percent. Cubic like mpv, so the same percentage
 * sounds the same here and at the computer. `gain` is what the entry of the
 * pool is made louder by, in dB; a browser's element ends at full volume.
 */
export function linkedVolume(ownPercent: number, outputPercent: number, gain = 0): number {
  const share = (ownPercent / 100) * (outputPercent / 100);
  return Number.isFinite(share) ? Math.min(Math.max(share, 0) ** 3 * 10 ** (gain / 20), 1) : 1;
}

/** The part of the browser's `MediaDeviceInfo` needed here. */
export interface SinkDevice {
  kind: string;
  deviceId: string;
  label: string;
}

/**
 * The devices this browser can play on, without the entries that only stand
 * for the default. A browser that has not been given leave yet lists them
 * without an id; those cannot be chosen and are left out.
 */
export function playableSinks(devices: readonly SinkDevice[]): SinkDevice[] {
  return devices.filter(
    (device) => device.kind === 'audiooutput' && !['', 'default', 'communications'].includes(device.deviceId),
  );
}

/** What the player offers as speeds. */
export const SPEEDS = [0.5, 0.75, 1, 1.25, 1.5, 1.75, 2, 2.5, 3];

/** Heights to choose from if a video does not name its own. */
export const COMMON_HEIGHTS = [360, 480, 720, 1080, 1440, 2160];

/** The heights to offer, from high to low: the video's own, or the common ones with the chosen one among them. */
export function heightChoices(own: readonly number[], chosen: number | null): number[] {
  const heights = own.length > 0 ? own : [...COMMON_HEIGHTS, ...(chosen === null ? [] : [chosen])];
  return [...new Set(heights)].sort((a, b) => b - a);
}

/** What of the app's state decides whether a browser can show the picture. */
export interface PictureAsk {
  master: number;
  allowPicture: boolean;
  showVideo: boolean;
  slots: readonly { path: string | null; isStream: boolean; live: boolean; duration: number | null; hasVideo: boolean }[];
}

/** A stream without an end cannot be fetched for a browser. One whose length is not known may be one. */
export function isEndless(slot: { isStream: boolean; live: boolean; duration: number | null }): boolean {
  return slot.isStream && (slot.live || !(slot.duration !== null && slot.duration > 0));
}

/** What the browser can show of `state`: the main output's file or stream, if that is allowed and it has a picture. */
export function pictureSource(state: PictureAsk | null): string | null {
  const main = state?.slots[state.master];
  if (!state || !main || !state.allowPicture || !state.showVideo) return null;
  if (main.path === null || !main.hasVideo || isEndless(main)) return null;
  if (main.isStream) return /^https?:/i.test(main.path) ? main.path : null;
  return /\.(mp4|m4v|webm|mkv|mov)$/i.test(main.path) ? main.path : null;
}
