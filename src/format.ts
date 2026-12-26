// Pure display helpers. No DOM and no Tauri imports, so Node can run this file
// directly in the tests.

import { getLanguage, locale, t } from './i18n.ts';
import type { AudioTrack, OutputDevice } from './types.ts';

/** Name the backend uses for "whatever the system default output is". */
export const AUTO_DEVICE = 'auto';
/** Name the backend uses for an output that makes no sound at the computer. */
export const NO_DEVICE = 'none';

/** `m:ss` below one hour, `h:mm:ss` from one hour on. */
export function formatTime(seconds: number): string {
  const total = Number.isFinite(seconds) && seconds > 0 ? Math.floor(seconds) : 0;
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = String(total % 60).padStart(2, '0');
  return h > 0 ? `${h}:${String(m).padStart(2, '0')}:${s}` : `${m}:${s}`;
}

/**
 * Time shown beside the position slider: "12:34 / 1:54:03". A live stream has
 * no end to name, so there it is the position alone: "12:34".
 */
/** Reads a time typed as `1:23`, `1:02:03` or seconds; null if empty or no time. */
export function parseTime(text: string): number | null {
  const parts = text.trim().replace(',', '.').split(':');
  if (parts.length > 3 || parts.some((part) => part === '' || !/^\d+(\.\d+)?$/.test(part))) return null;
  return parts.reduce((sum, part) => sum * 60 + Number(part), 0);
}

export function timeReadout(position: number, duration: number, live: boolean): string {
  // What is live has no length, and how long it has been on says nothing.
  return live ? '' : `${formatTime(position)} / ${formatTime(duration)}`;
}

// Film files carry ISO 639-2 codes. Intl resolves the "T" variants (deu, fra)
// everywhere, but not every runtime knows the bibliographic "B" variants.
const BIBLIOGRAPHIC_CODES: Record<string, string> = {
  alb: 'sq',
  arm: 'hy',
  baq: 'eu',
  bur: 'my',
  chi: 'zh',
  cze: 'cs',
  dut: 'nl',
  fre: 'fr',
  geo: 'ka',
  ger: 'de',
  gre: 'el',
  ice: 'is',
  mac: 'mk',
  mao: 'mi',
  may: 'ms',
  per: 'fa',
  rum: 'ro',
  slo: 'sk',
  tib: 'bo',
  wel: 'cy',
};

const displayNamesCache = new Map<string, Intl.DisplayNames | null>();

function displayNames(locale: string): Intl.DisplayNames | null {
  let names = displayNamesCache.get(locale);
  if (names === undefined) {
    try {
      names = new Intl.DisplayNames([locale], { type: 'language', fallback: 'none' });
    } catch {
      names = null;
    }
    displayNamesCache.set(locale, names);
  }
  return names;
}

function languageTag(code: string | null | undefined): string | null {
  const raw = (code ?? '').trim().toLowerCase().replace(/_/g, '-');
  if (raw === '' || raw === 'und') return null;
  return BIBLIOGRAPHIC_CODES[raw] ?? raw;
}

function nameIn(locale: string, tag: string): string | null {
  try {
    const name = displayNames(locale)?.of(tag);
    // Some runtimes hand the code back instead of reporting "unknown".
    if (!name || name.toLowerCase() === tag) return null;
    return name;
  } catch {
    // Intl throws for strings that are not a well-formed language tag.
    return null;
  }
}

/** Name of a language code in the language of the interface, or null if there is none. */
export function languageName(code: string | null | undefined): string | null {
  const tag = languageTag(code);
  return tag === null ? null : nameIn(getLanguage(), tag);
}

export function channelLabel(channels: number | null | undefined): string | null {
  if (channels === null || channels === undefined || !Number.isFinite(channels) || channels <= 0) return null;
  switch (channels) {
    case 1:
      return 'Mono';
    case 2:
      return 'Stereo';
    case 6:
      return '5.1';
    case 8:
      return '7.1';
    default:
      return t('channels', { count: channels });
  }
}

/** True if the title only repeats the language ("Deutsch", "German", "English"). */
function titleRepeatsLanguage(title: string, lang: string | null): boolean {
  const tag = languageTag(lang);
  if (tag === null) return false;
  const wanted = title.toLowerCase();
  // German, English and the language's own name cover what muxers usually write.
  return ['de', 'en', tag].some((locale) => nameIn(locale, tag)?.toLowerCase() === wanted);
}

function decimal(value: number, digits: number): string {
  return new Intl.NumberFormat(locale(), { maximumFractionDigits: digits }).format(value);
}

/** A file's size: "734 MB", "1.4 GB". */
export function sizeLabel(bytes: number): string {
  if (bytes >= 1e9) return `${decimal(bytes / 1e9, 1)} GB`;
  return bytes >= 1e6 ? `${decimal(bytes / 1e6, bytes < 1e7 ? 1 : 0)} MB` : `${decimal(bytes / 1e3, 0)} kB`;
}

/** Bits per second: "128 kbit/s", "5.2 Mbit/s". */
export function bitrateLabel(bits: number): string {
  return bits >= 1e6 ? `${decimal(bits / 1e6, 1)} Mbit/s` : `${decimal(bits / 1e3, 0)} kbit/s`;
}

const CODEC_NAMES: Record<string, string> = { h264: 'H.264', hevc: 'H.265 (HEVC)', mpeg2video: 'MPEG-2', mpeg4: 'MPEG-4' };

export function videoCodecLabel(codec: string): string {
  return CODEC_NAMES[codec] ?? codec.toUpperCase();
}

/** "23.976", "25": as many digits as frame rates are told with. */
export function fpsLabel(fps: number): string {
  return decimal(fps, 3);
}

/** What is known of a track beyond its label: "48 kHz · 128 kbit/s". */
export function trackQuality(track: AudioTrack): string {
  const parts: string[] = [];
  if (track.sampleRate !== null && track.sampleRate > 0) parts.push(`${decimal(track.sampleRate / 1000, 1)} kHz`);
  if (track.bitrate !== null && track.bitrate > 0) parts.push(bitrateLabel(track.bitrate));
  return parts.join(' · ');
}

/** Label of an audio track for the track select. `index` is its position in the list. */
export function trackLabel(track: AudioTrack, index: number): string {
  const language = languageName(track.lang);
  const title = track.title?.trim() || null;
  const parts: string[] = [];
  if (language !== null) {
    parts.push(language);
    if (title !== null && !titleRepeatsLanguage(title, track.lang)) parts.push(title);
  } else {
    parts.push(title ?? t('trackNumber', { number: index + 1 }));
  }
  const codec = track.codec?.trim();
  if (codec) parts.push(codec.toUpperCase());
  const channels = channelLabel(track.channels);
  if (channels !== null) parts.push(channels);
  return parts.join(' · ');
}

export function deviceLabel(device: OutputDevice): string {
  if (device.name === AUTO_DEVICE) return t('systemDefault');
  return device.description.trim() || device.name;
}

/**
 * Devices to offer in a select: the ones the backend marks as preferred, and
 * always a device that is currently in use (`selected`, of all outputs).
 */
export function visibleDevices(devices: OutputDevice[], selected: string[]): OutputDevice[] {
  return devices.filter((device) => device.preferred || selected.includes(device.name));
}

export interface DeviceOption {
  value: string;
  label: string;
  /** Cannot be chosen, here: another output plays on it. */
  disabled?: boolean;
}

/**
 * Options of the device select of one output: no device first, then the system
 * default and the visible devices. `current` is the device of this output; if it is no
 * longer in the list (unplugged) it still gets an option, so the select can
 * show what the backend reports. `selected` are the devices of all outputs, `taken`
 * those the other outputs play on: each device belongs to one output.
 */
export function deviceOptions(devices: OutputDevice[], selected: string[], current: string, taken: string[] = []): DeviceOption[] {
  const auto = devices.find((device) => device.name === AUTO_DEVICE) ?? { name: AUTO_DEVICE, description: '', preferred: true };
  const others = visibleDevices(devices, selected).filter((device) => device.name !== AUTO_DEVICE);
  const options = [
    { value: NO_DEVICE, label: t('noDevice') },
    ...[auto, ...others].map((device) => {
      const label = deviceLabel(device);
      return taken.includes(device.name) && device.name !== current ? { value: device.name, label: t('deviceTaken', { name: label }), disabled: true } : { value: device.name, label };
    }),
  ];
  if (!options.some((option) => option.value === current)) {
    options.push({ value: current, label: t('deviceUnavailable', { name: current }) });
  }
  return options;
}

/** A number of milliseconds with at most one decimal, e.g. "0,4 ms" ("0.4 ms" in English). */
export function formatMs(ms: number): string {
  // Adding 0 turns -0 into 0, so tiny negative values do not print as "-0".
  const rounded = Math.round(ms * 10) / 10 + 0;
  return `${rounded.toLocaleString(locale(), { maximumFractionDigits: 1 })} ms`;
}
