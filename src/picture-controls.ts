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
  /** With it there is a button that stops, too. */
  stop?(): void;
}

export interface PictureControls {
  /** Whether the picture can fill the screen here. */
  canFill: boolean;
  show(state: PlayerState, steering: Steering): void;
  /** Something that went wrong; empty to take it away. */
  say(text: string): void;
  /** Handles a key as the app's picture window does; false if it means nothing here. */
  key(event: KeyboardEvent): boolean;
}

// The browser opens the list of speeds in a window of its own, so it lies above the picture too.
const MARKUP = `
  <input class="position" type="range" min="0" max="0" step="1" value="0" data-i18n-label="position" />
  <div class="group">
    <button class="play icon-button steer" type="button">
      <svg class="icon icon-play" viewBox="0 0 24 24" aria-hidden="true"><path d="M8 5.2v13.6a.6.6 0 0 0 .92.5l10.6-6.8a.6.6 0 0 0 0-1L8.92 4.7a.6.6 0 0 0-.92.5z" /></svg>
      <svg class="icon icon-pause" viewBox="0 0 24 24" aria-hidden="true"><rect x="6" y="5" width="4.2" height="14" rx="1" /><rect x="13.8" y="5" width="4.2" height="14" rx="1" /></svg>
    </button>
    <button class="skip-back icon-button steer" type="button" data-i18n-label="skipBack" data-i18n-title="skipBack">
      <svg class="icon icon-line" viewBox="0 0 24 24" aria-hidden="true"><path d="M4 12.5a8 8 0 1 0 2.6-5.9M6.8 2.8v4h4" /><text x="12" y="16" text-anchor="middle">10</text></svg>
    </button>
    <button class="skip-ahead icon-button steer" type="button" data-i18n-label="skipAhead" data-i18n-title="skipAhead">
      <svg class="icon icon-line" viewBox="0 0 24 24" aria-hidden="true"><path d="M20 12.5a8 8 0 1 1-2.6-5.9M17.2 2.8v4h-4" /><text x="12" y="16" text-anchor="middle">10</text></svg>
    </button>
    <button class="stop icon-button steer" type="button" data-i18n-label="stop" data-i18n-title="stop">
      <svg class="icon" viewBox="0 0 24 24" aria-hidden="true"><rect x="6" y="6" width="12" height="12" rx="1.5" /></svg>
    </button>
    <button class="next icon-button steer" type="button" data-i18n-label="queueNext" data-i18n-title="queueNext">
      <svg class="icon" viewBox="0 0 24 24" aria-hidden="true"><path d="M5 5.2v13.6a.6.6 0 0 0 .93.5L16 12.6V19h3V5h-3v6.4L5.93 4.7A.6.6 0 0 0 5 5.2z" /></svg>
    </button>
    <button class="mute icon-button steer" type="button" data-i18n-label="mute" data-i18n-title="mute" aria-pressed="false">
      <svg class="icon" viewBox="0 0 24 24" aria-hidden="true"><path d="M4 9.5v5h3.5L12 19V5L7.5 9.5z" /><path class="icon-waves" d="M15.5 8.8a4.5 4.5 0 0 1 0 6.4M18 6.3a8 8 0 0 1 0 11.4" /><path class="icon-cross" d="M15.5 9.5l5 5M20.5 9.5l-5 5" /></svg>
    </button>
    <input class="volume steer" type="range" min="0" max="100" step="1" value="100" data-i18n-label="generalVolume" data-i18n-title="generalVolume" />
    <button class="take" type="button" data-i18n="controlTake" hidden></button>
    <span class="locked" data-i18n="controlLocked" hidden></span>
    <span class="time">0:00 / 0:00</span>
  </div>
  <span class="message" role="alert"></span>
  <div class="group">
    <select class="speed steer" data-i18n-label="speed" data-i18n-title="speed"></select>
    <button class="full icon-button" type="button" data-i18n-label="fullScreen" data-i18n-title="fullScreen">
      <svg class="icon icon-line" viewBox="0 0 24 24" aria-hidden="true"><path class="enter" d="M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5" /><path class="leave" d="M9 4v5H4M20 9h-5V4M15 20v-5h5M4 15h5v5" /></svg>
    </button>
  </div>`;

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
  const speedSelect = find<HTMLSelectElement>('.speed');
  const volume = find<HTMLInputElement>('.volume');
  const muteButton = find<HTMLButtonElement>('.mute');
  const nextButton = find<HTMLButtonElement>('.next');
  const stopButton = find<HTMLButtonElement>('.stop');
  const fullButton = find<HTMLButtonElement>('.full');
  const takeButton = find('.take');
  const locked = find('.locked');
  const message = find('.message');

  let state: PlayerState | null = null;
  let steers = false;
  let language = '';
  let canFill = true;
  /** The volume to go back to when the sound is switched on again. */
  let loud = 100;
  /** The slider being dragged; it is not moved meanwhile. */
  let held: HTMLInputElement | null = null;

  const { run } = options;
  const togglePlay = (): void => run(state?.playing ? backend.pause : backend.play);
  const skip = (seconds: number): void => run(() => backend.skip(seconds));
  const setVolume = (value: number): void => run(() => backend.setGeneralVolume(Math.min(Math.max(value, 0), 100)));

  const toggleMute = (): void => {
    const now = state?.volume ?? 100;
    if (now > 0) loud = now;
    setVolume(now > 0 ? 0 : loud);
  };
  const next = (): void => {
    if ((state?.queue.length ?? 0) > 0) run(backend.nextTitle);
  };

  playButton.addEventListener('click', togglePlay);
  muteButton.addEventListener('click', toggleMute);
  nextButton.addEventListener('click', next);
  stopButton.addEventListener('click', () => options.stop?.());
  find('.skip-back').addEventListener('click', () => skip(-SKIP_S));
  find('.skip-ahead').addEventListener('click', () => skip(SKIP_S));
  fullButton.addEventListener('click', () => options.toggleFull(false));
  takeButton.addEventListener('click', () => options.takeControl?.());
  speedSelect.addEventListener('change', () => {
    const speed = Number(speedSelect.value);
    // Else the arrow keys would go on changing it.
    speedSelect.blur();
    run(() => backend.setSpeed(speed));
  });
  let speedsShown = '';
  const showSpeed = (now: number): void => {
    // Not while the list is open.
    if (document.activeElement === speedSelect) return;
    const speeds = SPEEDS.includes(now) ? SPEEDS : [...SPEEDS, now].sort((a, b) => a - b);
    const labels = speeds.map((speed) => `${String(speed).replace('.', decimalSeparator())}×`);
    if (labels.join() !== speedsShown) {
      speedsShown = labels.join();
      speedSelect.replaceChildren(...speeds.map((speed, index) => new Option(labels[index], String(speed))));
    }
    speedSelect.value = String(now);
  };
  for (const slider of [position, volume]) {
    slider.addEventListener('pointerdown', () => (held = slider));
    slider.addEventListener('input', () => fill(slider));
    slider.addEventListener('change', () => {
      const value = Number(slider.value);
      if (slider === position) run(() => backend.seek(value));
      else setVolume(value);
      held = null;
    });
  }
  for (const end of ['pointerup', 'pointercancel']) window.addEventListener(end, () => window.setTimeout(() => (held = null)));

  /** Colours the part of a slider before its thumb. */
  const fill = (slider: HTMLInputElement): void => {
    const max = Number(slider.max);
    slider.style.setProperty('--share', `${max > 0 ? (Number(slider.value) / max) * 100 : 0}%`);
  };

  return {
    get canFill() {
      return canFill;
    },
    set canFill(can) {
      canFill = can;
      fullButton.hidden = !can;
    },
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
      fill(position);
      fill(volume);
      nextButton.hidden = !steers || next.queue.length === 0;
      stopButton.hidden = !steers || options.stop === undefined;
      muteButton.setAttribute('aria-pressed', String(next.volume <= 0));
      time.textContent = next.live ? 'Live' : `${formatTime(next.position)} / ${formatTime(next.duration)}`;
      showSpeed(next.speed);
      speedSelect.disabled = next.live;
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
      steering.m = toggleMute;
      steering.n = next;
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
