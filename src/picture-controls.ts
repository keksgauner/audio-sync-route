// The controls below or over the picture: in the app's own picture window on
// Windows, in the browser's picture windows, and over the picture in full
// screen. On Linux the app's window is made of native widgets, see
// picture_window.rs; keys and steps are the same.

import * as backend from './backend.ts';
import { decimalSeparator, t, translatePage } from './i18n.ts';
import { formatTime } from './format.ts';
import { SPEEDS } from './listen.ts';
import type { PlayerState } from './types.ts';

/** The buttons and arrow keys jump this far, in seconds. */
const SKIP_S = 10;
const VOLUME_STEP = 5;
/** Over the picture the controls go once nothing moved for this long, in ms. */
const IDLE_MS = 2500;

/** `watching`: only after "Take control". `locked`: only the computer steers. */
export type Steering = 'active' | 'watching' | 'locked';

export interface PictureControlsOptions {
  /** Sends a command and shows the state it returns. */
  run(command: () => Promise<PlayerState>): void;
  toggleFull(onlyLeave: boolean): void;
  takeControl?(): void;
}

export interface PictureControls {
  show(state: PlayerState, steering: Steering): void;
  /** Something that went wrong; empty to take it away. */
  say(text: string): void;
  /** Handles a key as the app's picture window does; false if it means nothing here. */
  key(event: KeyboardEvent): boolean;
}

// A button for the speed instead of a list: a list would open under the picture's edge and outlive the controls.
const MARKUP = `
  <button class="skip-back steer" type="button" data-i18n-label="skipBack" data-i18n-title="skipBack">−10 s</button>
  <button class="play icon-button steer" type="button">
    <svg class="icon icon-play" viewBox="0 0 24 24" aria-hidden="true"><path d="M8 5.2v13.6a.6.6 0 0 0 .92.5l10.6-6.8a.6.6 0 0 0 0-1L8.92 4.7a.6.6 0 0 0-.92.5z" /></svg>
    <svg class="icon icon-pause" viewBox="0 0 24 24" aria-hidden="true"><rect x="6" y="5" width="4.2" height="14" rx="1" /><rect x="13.8" y="5" width="4.2" height="14" rx="1" /></svg>
  </button>
  <button class="skip-ahead steer" type="button" data-i18n-label="skipAhead" data-i18n-title="skipAhead">+10 s</button>
  <button class="take" type="button" data-i18n="controlTake" hidden></button>
  <span class="locked" data-i18n="controlLocked" hidden></span>
  <input class="position" type="range" min="0" max="0" step="1" value="0" data-i18n-label="position" />
  <span class="time">0:00 / 0:00</span>
  <span class="message" role="alert"></span>
  <button class="speed steer" type="button" data-i18n-label="speed" data-i18n-title="speed">1×</button>
  <input class="volume steer" type="range" min="0" max="100" step="1" value="100" data-i18n-label="generalVolume" data-i18n-title="generalVolume" />
  <button class="full icon-button" type="button" data-i18n-label="fullScreen" data-i18n-title="fullScreen">
    <svg class="icon icon-line" viewBox="0 0 24 24" aria-hidden="true"><path d="M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5" /></svg>
  </button>`;

export function createPictureControls(root: HTMLElement, options: PictureControlsOptions): PictureControls {
  root.innerHTML = MARKUP;
  const find = <T extends HTMLElement = HTMLElement>(selector: string): T => {
    const el = root.querySelector<T>(selector);
    if (el === null) throw new Error(`${selector} is missing`);
    return el;
  };
  const playButton = find<HTMLButtonElement>('.play');
  const position = find<HTMLInputElement>('.position');
  const time = find('.time');
  const speedButton = find<HTMLButtonElement>('.speed');
  const volume = find<HTMLInputElement>('.volume');
  const takeButton = find('.take');
  const locked = find('.locked');
  const message = find('.message');

  let state: PlayerState | null = null;
  let steers = false;
  let language = '';
  /** The slider being dragged; it is not moved meanwhile. */
  let held: HTMLInputElement | null = null;

  const { run } = options;
  const togglePlay = (): void => run(state?.playing ? backend.pause : backend.play);
  const skip = (seconds: number): void => run(() => backend.skip(seconds));
  const setVolume = (value: number): void => run(() => backend.setGeneralVolume(Math.min(Math.max(value, 0), 100)));

  playButton.addEventListener('click', togglePlay);
  find('.skip-back').addEventListener('click', () => skip(-SKIP_S));
  find('.skip-ahead').addEventListener('click', () => skip(SKIP_S));
  find('.full').addEventListener('click', () => options.toggleFull(false));
  takeButton.addEventListener('click', () => options.takeControl?.());
  speedButton.addEventListener('click', () => {
    const now = state?.speed ?? 1;
    run(() => backend.setSpeed(SPEEDS.find((speed) => speed > now) ?? SPEEDS[0]));
  });
  for (const slider of [position, volume]) {
    slider.addEventListener('pointerdown', () => (held = slider));
    slider.addEventListener('change', () => {
      const value = Number(slider.value);
      if (slider === position) run(() => backend.seek(value));
      else setVolume(value);
      held = null;
    });
  }
  for (const end of ['pointerup', 'pointercancel']) window.addEventListener(end, () => window.setTimeout(() => (held = null)));

  return {
    show(next, steering) {
      state = next;
      steers = steering === 'active';
      if (language !== next.language) {
        language = next.language;
        translatePage(root);
      }
      for (const el of root.querySelectorAll<HTMLElement>('.steer')) el.hidden = !steers;
      takeButton.hidden = steering !== 'watching';
      locked.hidden = steering !== 'locked';
      playButton.classList.toggle('playing', next.playing);
      const playLabel = t(next.playing ? 'pause' : 'play');
      if (playButton.title !== playLabel) {
        playButton.title = playLabel;
        playButton.setAttribute('aria-label', playLabel);
      }
      position.disabled = !steers || next.live || next.duration <= 0;
      position.max = String(Math.floor(next.duration));
      if (held !== position) position.value = String(next.position);
      if (held !== volume) volume.value = String(next.volume);
      time.textContent = next.live ? 'Live' : `${formatTime(next.position)} / ${formatTime(next.duration)}`;
      speedButton.textContent = `${String(next.speed).replace('.', decimalSeparator())}×`;
      speedButton.disabled = next.live;
    },
    say(text) {
      if (message.textContent !== text) message.textContent = text;
    },
    key(event) {
      if (event.ctrlKey || event.altKey || event.metaKey) return false;
      const steering: Record<string, () => void> = {
        ' ': togglePlay,
        ArrowLeft: () => skip(-SKIP_S),
        ArrowRight: () => skip(SKIP_S),
        ArrowUp: () => setVolume((state?.volume ?? 100) + VOLUME_STEP),
        ArrowDown: () => setVolume((state?.volume ?? 100) - VOLUME_STEP),
      };
      const always: Record<string, () => void> = {
        f: () => options.toggleFull(false),
        F11: () => options.toggleFull(false),
        Escape: () => options.toggleFull(true),
      };
      const name = event.key.length === 1 ? event.key.toLowerCase() : event.key;
      const action = always[name] ?? (steers ? steering[name] : undefined);
      if (!action) return false;
      action();
      return true;
    },
  };
}

/** Has a window's keys go to its controls, also while a button or slider in it has the focus. */
export function followKeys(controls: PictureControls): void {
  window.addEventListener(
    'keydown',
    (event) => {
      if (controls.key(event)) event.preventDefault();
    },
    true,
  );
  // A button acts on the space bar when it is let go; without control "Take control" may have it.
  window.addEventListener(
    'keyup',
    (event) => {
      if (event.key === ' ' && !(event.target instanceof Element && event.target.closest('.take') !== null)) event.preventDefault();
    },
    true,
  );
}

/** Marks `box` as `idle` while nothing moves over it, which takes controls and mouse pointer away. */
export function hideWhenIdle(box: HTMLElement): void {
  let timer: number | undefined;
  const wake = (): void => {
    box.classList.remove('idle');
    window.clearTimeout(timer);
    timer = window.setTimeout(() => box.classList.add('idle'), IDLE_MS);
  };
  for (const event of ['pointermove', 'pointerdown', 'keydown', 'focusin', 'input']) box.addEventListener(event, wake);
  wake();
}

/**
 * Fills the screen with `box`, or leaves that again. A phone turns the picture
 * sideways where the browser lets it. An iPhone only does this with the video
 * itself, in its own player.
 */
export function toggleFullscreen(box: HTMLElement, video: HTMLVideoElement, onlyLeave = false): void {
  if (document.fullscreenElement !== null && document.fullscreenElement !== undefined) {
    void document.exitFullscreen();
    return;
  }
  if (onlyLeave) return;
  if (typeof box.requestFullscreen === 'function') {
    const turn = async (): Promise<void> => {
      await box.requestFullscreen();
      const orientation = screen.orientation as ScreenOrientation & { lock?: (to: string) => Promise<void> };
      if (window.matchMedia('(pointer: coarse)').matches && video.videoWidth >= video.videoHeight) await orientation?.lock?.('landscape');
    };
    // Refused, or nothing to turn: the picture stays as it is.
    void turn().catch(() => undefined);
    return;
  }
  (video as HTMLVideoElement & { webkitEnterFullscreen?: () => void }).webkitEnterFullscreen?.();
}

/** Whether `toggleFullscreen` can do anything in this browser. */
export function canFillScreen(video: HTMLVideoElement): boolean {
  return document.fullscreenEnabled === true || 'webkitEnterFullscreen' in video;
}
