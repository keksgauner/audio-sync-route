// The film's picture in a browser on the remote control: a silent video
// element that plays the main output's file and keeps itself in step with the
// app's clock, the way a linked browser does with the sound.

import * as backend from './backend.ts';
import { addSample, type ClockSample, nextSeekLead, pictureSource, positionAt, steer } from './listen.ts';
import { t } from './i18n.ts';
import type { PlayerState } from './types.ts';

/** How often the app's clock is read, in ms. */
const CLOCK_MS = 500;
/** How often the picture is steered, in ms. */
const STEER_MS = 250;
/** At rest the picture may be this far from the position, in seconds. */
const REST_TOLERANCE_S = 0.05;
/** How often a stream's picture that is still being fetched is asked for again, in ms. */
const FETCH_MS = 1500;

/** `fetching`: the app gets the stream's picture first. `failed`: it could not. */
export type PictureView = 'none' | 'fetching' | 'failed' | 'loading' | 'showing' | 'unplayable';

/** What to say in the picture's place; nothing while it shows. */
export function pictureViewText(view: PictureView): string {
  switch (view) {
    case 'fetching':
      return t('pictureFetching');
    case 'failed':
      return t('pictureFetchFailed');
    case 'loading':
      return t('pictureLoading');
    case 'unplayable':
      return t('pictureUnplayable');
    default:
      return '';
  }
}

export interface BrowserPicture {
  /** Follows the app's state; tells what the element shows now. */
  update(state: PlayerState | null): PictureView;
}

export function createBrowserPicture(video: HTMLVideoElement, changed: () => void): BrowserPicture {
  let source: string | null = null;
  let view: PictureView = 'none';
  let samples: ClockSample[] = [];
  let clockBusy = false;
  let seekLead = 0.15;
  let afterSeek = false;
  let clockTimer: number | undefined;
  let steerTimer: number | undefined;
  let fetchTimer: number | undefined;

  video.muted = true;
  video.playsInline = true;

  function show(next: PictureView): void {
    if (view === next) return;
    view = next;
    // Nothing to keep in step.
    if (next === 'unplayable') stopFollowing();
    video.hidden = next !== 'showing' && next !== 'loading';
    changed();
  }

  async function readClock(): Promise<void> {
    if (clockBusy) return;
    clockBusy = true;
    const sentAt = performance.now();
    try {
      const clock = await backend.getPlainClock();
      samples = addSample(samples, { sentAt, receivedAt: performance.now(), ...clock });
    } catch {
      // The header says that the connection is gone; the picture just waits.
    } finally {
      clockBusy = false;
    }
  }

  function follow(): void {
    const last = samples[samples.length - 1];
    const position = positionAt(samples, performance.now());
    if (!last || position === null || video.readyState < 1) return;
    if (!last.playing) {
      if (!video.paused) video.pause();
      if (Math.abs(video.currentTime - position) > REST_TOLERANCE_S) video.currentTime = position;
      afterSeek = false;
      return;
    }
    if (video.seeking) return;
    if (video.paused) void video.play().catch(() => undefined);
    const drift = (video.currentTime - position) / last.speed;
    if (afterSeek) {
      seekLead = nextSeekLead(seekLead, drift);
      afterSeek = false;
    }
    const action = steer(drift, last.speed);
    if (action.kind === 'seek') {
      video.playbackRate = last.speed;
      video.currentTime = Math.max(position + seekLead * last.speed, 0);
      afterSeek = true;
    } else if (video.playbackRate !== action.rate) {
      video.playbackRate = action.rate;
    }
  }

  function stopFollowing(): void {
    window.clearInterval(clockTimer);
    window.clearInterval(steerTimer);
    clockTimer = steerTimer = undefined;
    samples = [];
  }

  function stop(): void {
    stopFollowing();
    window.clearTimeout(fetchTimer);
    video.pause();
    video.removeAttribute('src');
    video.load();
  }

  function load(wanted: string): void {
    show('loading');
    video.src = backend.pictureUrl(wanted);
    void readClock();
    clockTimer = window.setInterval(() => void readClock(), CLOCK_MS);
    steerTimer = window.setInterval(follow, STEER_MS);
  }

  /** Asks until the app has the stream's picture. */
  async function fetchFirst(wanted: string): Promise<void> {
    let status: 'none' | 'pending' | 'ready' = 'pending';
    try {
      status = (await backend.getPictureStatus()).status;
    } catch {
      // The connection is gone for now; asked again.
    }
    // Something else is loaded by now.
    if (source !== wanted) return;
    if (status === 'ready') load(wanted);
    else if (status === 'none') show('failed');
    else fetchTimer = window.setTimeout(() => void fetchFirst(wanted), FETCH_MS);
  }

  // As in the app's picture window: a double-click fills the screen.
  video.addEventListener('dblclick', () => {
    if (document.fullscreenElement) void document.exitFullscreen();
    else void video.requestFullscreen?.().catch(() => undefined);
  });
  video.addEventListener('loadeddata', () => {
    // A file whose picture the browser cannot decode loads as sound alone.
    if (source !== null) show(video.videoWidth > 0 ? 'showing' : 'unplayable');
  });
  video.addEventListener('error', () => {
    if (source !== null) show('unplayable');
  });

  return {
    update(state) {
      const path = pictureSource(state);
      const main = state?.slots[state.master];
      // The same video in another quality is another file.
      const wanted = path !== null && main?.height != null ? `${path}#${main.height}` : path;
      if (wanted === source) return view;
      source = wanted;
      stop();
      if (wanted === null) {
        show('none');
        return view;
      }
      // A video the app fetches for playback is there already.
      if (main?.isStream && !main.fetched) {
        show('fetching');
        void fetchFirst(wanted);
      } else {
        load(wanted);
      }
      return view;
    },
  };
}
