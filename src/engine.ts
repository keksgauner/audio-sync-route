// Interim playback engine on the Web Audio API. The planned Rust core will
// replace it behind the same surface; the UI must not reach around this module.

import { ANALYSIS_RATE, estimateOffset, toMono, type OffsetEstimate } from './sync';

export type TrackId = 0 | 1;

export interface TrackInfo {
  name: string;
  /** Length in seconds. */
  duration: number;
  channels: number;
  /** Min/max pairs over the whole file, for drawing. */
  peaks: Float32Array;
}

interface Track {
  buffer: AudioBuffer | null;
  info: TrackInfo | null;
  gain: GainNode;
  source: AudioBufferSourceNode | null;
  volume: number;
  muted: boolean;
  solo: boolean;
}

const PEAK_BUCKETS = 4000;
/** Lead time before sources start, so both are scheduled on the same clock tick. */
const START_LEAD = 0.06;
/** Only this much of each file is analysed for the offset, in seconds. */
const ANALYSIS_SECONDS = 90;

function computePeaks(buffer: AudioBuffer): Float32Array {
  const peaks = new Float32Array(PEAK_BUCKETS * 2);
  const data = buffer.getChannelData(0);
  const step = data.length / PEAK_BUCKETS;
  for (let i = 0; i < PEAK_BUCKETS; i++) {
    let min = 0;
    let max = 0;
    const end = Math.min(data.length, Math.floor((i + 1) * step));
    for (let j = Math.floor(i * step); j < end; j++) {
      const v = data[j];
      if (v < min) min = v;
      if (v > max) max = v;
    }
    peaks[i * 2] = min;
    peaks[i * 2 + 1] = max;
  }
  return peaks;
}

export class Engine {
  private ctx = new AudioContext();
  private master = this.ctx.createGain();
  private tracks: [Track, Track];
  private offsetMs = 0;
  private playing = false;
  /** Timeline position (seconds) at which playback was last started or paused. */
  private anchor = 0;
  /** Context time that corresponds to `anchor` while playing. */
  private anchorCtxTime = 0;

  constructor() {
    this.master.connect(this.ctx.destination);
    this.tracks = [this.makeTrack(), this.makeTrack()];
  }

  private makeTrack(): Track {
    const gain = this.ctx.createGain();
    gain.connect(this.master);
    return { buffer: null, info: null, gain, source: null, volume: 1, muted: false, solo: false };
  }

  async load(id: TrackId, file: File): Promise<TrackInfo> {
    const buffer = await this.ctx.decodeAudioData(await file.arrayBuffer());
    const info: TrackInfo = {
      name: file.name,
      duration: buffer.duration,
      channels: buffer.numberOfChannels,
      peaks: computePeaks(buffer),
    };
    const wasPlaying = this.playing;
    this.pause();
    this.tracks[id].buffer = buffer;
    this.tracks[id].info = info;
    this.anchor = Math.min(this.anchor, this.duration());
    if (wasPlaying) void this.play();
    return info;
  }

  info(id: TrackId): TrackInfo | null {
    return this.tracks[id].info;
  }

  /** Seconds a track waits on the shared timeline before its first sample. */
  delay(id: TrackId): number {
    const seconds = this.offsetMs / 1000;
    return id === 1 ? Math.max(0, seconds) : Math.max(0, -seconds);
  }

  /** Length of the shared timeline in seconds. */
  duration(): number {
    let total = 0;
    for (const id of [0, 1] as const) {
      const info = this.tracks[id].info;
      if (info) total = Math.max(total, info.duration + this.delay(id));
    }
    return total;
  }

  position(): number {
    if (!this.playing) return this.anchor;
    return Math.min(this.duration(), this.anchor + Math.max(0, this.ctx.currentTime - this.anchorCtxTime));
  }

  isPlaying(): boolean {
    return this.playing;
  }

  async play(): Promise<void> {
    if (this.playing || this.duration() === 0) return;
    await this.ctx.resume();
    if (this.anchor >= this.duration()) this.anchor = 0;
    const startAt = this.ctx.currentTime + START_LEAD;
    for (const id of [0, 1] as const) {
      const track = this.tracks[id];
      if (!track.buffer) continue;
      const local = this.anchor - this.delay(id);
      if (local >= track.buffer.duration) continue;
      const source = this.ctx.createBufferSource();
      source.buffer = track.buffer;
      source.connect(track.gain);
      if (local >= 0) source.start(startAt, local);
      else source.start(startAt - local, 0);
      track.source = source;
    }
    this.anchorCtxTime = startAt;
    this.playing = true;
  }

  pause(): void {
    if (!this.playing) return;
    this.anchor = this.position();
    this.playing = false;
    for (const track of this.tracks) {
      track.source?.stop();
      track.source?.disconnect();
      track.source = null;
    }
  }

  seek(seconds: number): void {
    const wasPlaying = this.playing;
    this.pause();
    this.anchor = Math.min(Math.max(0, seconds), this.duration());
    if (wasPlaying) void this.play();
  }

  getOffsetMs(): number {
    return this.offsetMs;
  }

  /** Delay of track B relative to track A in ms; negative delays track A. */
  setOffsetMs(ms: number): void {
    const wasPlaying = this.playing;
    this.pause();
    this.offsetMs = ms;
    this.anchor = Math.min(this.anchor, this.duration());
    if (wasPlaying) void this.play();
  }

  setVolume(id: TrackId, volume: number): void {
    this.tracks[id].volume = volume;
    this.applyGains();
  }

  setMuted(id: TrackId, muted: boolean): void {
    this.tracks[id].muted = muted;
    this.applyGains();
  }

  setSolo(id: TrackId, solo: boolean): void {
    this.tracks[id].solo = solo;
    this.applyGains();
  }

  setMasterVolume(volume: number): void {
    this.master.gain.value = volume;
  }

  private applyGains(): void {
    const anySolo = this.tracks.some((t) => t.solo);
    for (const track of this.tracks) {
      const audible = !track.muted && (!anySolo || track.solo);
      track.gain.gain.value = audible ? track.volume : 0;
    }
  }

  /** Estimates the offset from the loaded files; null if a file is missing or too short. */
  detectOffset(maxLagMs: number): OffsetEstimate | null {
    const [a, b] = this.tracks.map((t) => t.buffer);
    if (!a || !b) return null;
    const mono = (buf: AudioBuffer) => {
      const channels = Array.from({ length: buf.numberOfChannels }, (_, c) => buf.getChannelData(c));
      return toMono(channels, buf.sampleRate, ANALYSIS_RATE, ANALYSIS_SECONDS);
    };
    return estimateOffset(mono(a), mono(b), ANALYSIS_RATE, maxLagMs);
  }
}
