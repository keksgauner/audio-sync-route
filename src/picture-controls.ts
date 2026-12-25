// The controls in the picture's own window on Windows. On Linux that window is
// made of native widgets, see picture_window.rs; keys and steps are the same.

import * as backend from './backend.ts';
import { decimalSeparator, getLanguage, isLanguage, setLanguage, t, translatePage } from './i18n.ts';
import { formatTime } from './format.ts';
import { SPEEDS } from './listen.ts';
import type { PlayerState } from './types.ts';

const POLL_MS = 250;
/** The buttons and arrow keys jump this far, in seconds. */
const SKIP_S = 10;
const VOLUME_STEP = 5;

function $<T extends HTMLElement = HTMLElement>(selector: string): T {
  const el = document.querySelector<T>(selector);
  if (el === null) throw new Error(`${selector} is missing`);
  return el;
}

const playButton = $<HTMLButtonElement>('#play');
const position = $<HTMLInputElement>('#position');
const time = $('#time');
const speedButton = $<HTMLButtonElement>('#speed');
const volume = $<HTMLInputElement>('#volume');

let state: PlayerState | null = null;
/** Commands under way; answers of polls would briefly undo what they change. */
let pending = 0;
/** The slider being dragged; it is not moved meanwhile. */
let held: HTMLInputElement | null = null;

function show(next: PlayerState): void {
  state = next;
  if (isLanguage(next.language) && next.language !== getLanguage()) {
    setLanguage(next.language);
    document.documentElement.lang = next.language;
    translatePage(document);
  }
  playButton.classList.toggle('playing', next.playing);
  playButton.title = t(next.playing ? 'pause' : 'play');
  playButton.setAttribute('aria-label', playButton.title);
  position.disabled = next.live || next.duration <= 0;
  position.max = String(Math.floor(next.duration));
  if (held !== position) position.value = String(next.position);
  if (held !== volume) volume.value = String(next.volume);
  time.textContent = next.live ? 'Live' : `${formatTime(next.position)} / ${formatTime(next.duration)}`;
  speedButton.textContent = `${String(next.speed).replace('.', decimalSeparator())}×`;
  speedButton.disabled = next.live;
}

async function run(command: () => Promise<PlayerState>): Promise<void> {
  pending += 1;
  try {
    show(await command());
  } catch (error) {
    // This window has no place for messages; the log in the settings has.
    void backend.logFromWindow(error instanceof Error ? error.message : String(error)).catch(() => undefined);
  } finally {
    pending -= 1;
  }
}

async function poll(): Promise<void> {
  try {
    const next = await backend.getState();
    if (pending === 0) show(next);
  } catch {
    // Asked again in a moment.
  }
  window.setTimeout(() => void poll(), POLL_MS);
}

const togglePlay = (): void => void run(state?.playing ? backend.pause : backend.play);
const skip = (seconds: number): void => void run(() => backend.skip(seconds));
const setVolume = (value: number): void => void run(() => backend.setGeneralVolume(Math.min(Math.max(value, 0), 100)));
const toggleFull = (onlyLeave: boolean): void => void backend.togglePictureFullscreen(onlyLeave).catch(() => undefined);

playButton.addEventListener('click', togglePlay);
$('#skip-back').addEventListener('click', () => skip(-SKIP_S));
$('#skip-ahead').addEventListener('click', () => skip(SKIP_S));
$('#full').addEventListener('click', () => toggleFull(false));
speedButton.addEventListener('click', () => {
  const now = state?.speed ?? 1;
  void run(() => backend.setSpeed(SPEEDS.find((speed) => speed > now) ?? SPEEDS[0]));
});
for (const slider of [position, volume]) {
  slider.addEventListener('pointerdown', () => (held = slider));
  slider.addEventListener('change', () => {
    const value = Number(slider.value);
    if (slider === position) void run(() => backend.seek(value));
    else setVolume(value);
    held = null;
  });
}
window.addEventListener('pointerup', () => window.setTimeout(() => (held = null)));

window.addEventListener('keydown', (event) => {
  if (event.ctrlKey || event.altKey || event.metaKey) return;
  const keys: Record<string, () => void> = {
    ' ': togglePlay,
    ArrowLeft: () => skip(-SKIP_S),
    ArrowRight: () => skip(SKIP_S),
    ArrowUp: () => setVolume((state?.volume ?? 100) + VOLUME_STEP),
    ArrowDown: () => setVolume((state?.volume ?? 100) - VOLUME_STEP),
    f: () => toggleFull(false),
    F11: () => toggleFull(false),
    Escape: () => toggleFull(true),
  };
  const action = keys[event.key.length === 1 ? event.key.toLowerCase() : event.key];
  if (!action) return;
  // Also keeps a focused button or slider from taking the key as its own.
  event.preventDefault();
  action();
}, true);
// A button acts on the space bar when it is let go.
window.addEventListener('keyup', (event) => {
  if (event.key === ' ') event.preventDefault();
}, true);

void poll();
