// The panel "listen on this device" of the browser remote: this device plays
// what an output plays and keeps itself in step with the app. The sound comes
// as a file from the app; the logic of keeping step lives in `listen.ts`.

import * as backend from './backend.ts';
import { formatMs } from './format.ts';
import { t } from './i18n.ts';
import {
  addSample,
  listenTarget,
  nextSeekLead,
  parseDelay,
  positionAt,
  steer,
  type ClockSample,
} from './listen.ts';
import type { PlayerState, SlotState } from './types.ts';

/** How often the app's clock is asked. */
const CLOCK_MS = 500;
/** How often the playback is compared with the clock and steered. */
const STEER_MS = 200;
/** How often a sound file that is still being written is asked for again. */
const PREPARE_MS = 1000;
/** A jump aims this far ahead at first; the device then shows how long it really takes. */
const FIRST_SEEK_LEAD_S = 0.15;
/** Paused, the place is only corrected when it is off by more than this. */
const REST_TOLERANCE_S = 0.05;
/** Where this device's delay is kept. */
const DELAY_KEY = 'audiosyncroute.listenDelay';
/**
 * A moment of silence. Playing it in the click that switches listening on
 * gives the element the right to play later, when the real sound is ready.
 */
const SILENCE =
  'data:audio/wav;base64,UklGRiYAAABXQVZFZm10IBAAAAABAAEAQB8AAEAfAAABAAgAZGF0YQIAAACAgA==';

function required<T extends HTMLElement>(root: ParentNode, selector: string): T {
  const el = root.querySelector<T>(selector);
  if (!el) throw new Error(`missing element: ${selector}`);
  return el;
}

function storedDelay(): number {
  try {
    return parseDelay(localStorage.getItem(DELAY_KEY) ?? '');
  } catch {
    // Storage can be switched off; then the delay starts at 0.
    return 0;
  }
}

export interface Listening {
  /** Brings the panel in line with the state; called with every state that arrives. */
  render(state: PlayerState | null): void;
}

/** What the output plays, if this device can play it too: a file with an audio track. */
function soundKey(slot: SlotState | undefined): string | null {
  return slot && slot.path !== null && !slot.isStream && slot.track !== null ? `${slot.track}\n${slot.path}` : null;
}

export function createListening(panel: HTMLElement, outputLabel: (index: number) => string): Listening {
  const toggle = required<HTMLButtonElement>(panel, '#listen-toggle');
  const outputSelect = required<HTMLSelectElement>(panel, '#listen-output');
  const delayInput = required<HTMLInputElement>(panel, '#listen-delay');
  const status = required<HTMLElement>(panel, '#listen-status');
  const audio = required<HTMLAudioElement>(panel, '#listen-audio');

  let state: PlayerState | null = null;
  let on = false;
  /** The output listened to; null until the first state says which there are. */
  let chosen: number | null = null;
  let delayMs = storedDelay();
  delayInput.value = String(delayMs);

  /** What the sound in the element belongs to. */
  let loadedKey: string | null = null;
  /** The sound for `wantedKey` is being written or asked for. */
  let wantedKey: string | null = null;
  /** The file is there and the element has it. */
  let ready = false;
  /** There is no sound to have for `wantedKey`. */
  let failed = false;
  let asking = false;
  let askedAt = 0;
  /** The browser refused to play without a tap. */
  let blocked = false;

  let samples: ClockSample[] = [];
  let clockBusy = false;
  let seekLead = FIRST_SEEK_LEAD_S;
  /** The last thing done was a jump; what is left of the gap tells how long jumps take. */
  let afterSeek = false;
  let clockTimer: number | undefined;
  let steerTimer: number | undefined;
  let outputsSignature = '';

  // Small changes of speed are done by resampling: stretching in time would be heard.
  for (const name of ['preservesPitch', 'mozPreservesPitch', 'webkitPreservesPitch']) {
    if (name in audio) (audio as unknown as Record<string, boolean>)[name] = false;
  }

  function say(text: string): void {
    if (status.textContent !== text) status.textContent = text;
  }

  function play(): void {
    void audio.play().then(
      () => {
        blocked = false;
      },
      (error: unknown) => {
        // Interrupted by a pause or a new file is no refusal.
        if (error instanceof DOMException && error.name === 'NotAllowedError') blocked = true;
      },
    );
  }

  function dropSound(): void {
    audio.pause();
    audio.removeAttribute('src');
    audio.load();
    loadedKey = null;
    ready = false;
  }

  async function readClock(): Promise<void> {
    if (clockBusy) return;
    clockBusy = true;
    const sentAt = performance.now();
    try {
      const clock = await backend.getClock();
      samples = addSample(samples, { sentAt, receivedAt: performance.now(), ...clock });
    } catch {
      // The next reading tries again; until then the clock runs on as estimated.
    } finally {
      clockBusy = false;
    }
  }

  /** Asks the app for the sound of the chosen output until it is there. */
  function prepare(index: number, key: string): void {
    if (asking || performance.now() - askedAt < PREPARE_MS) return;
    asking = true;
    askedAt = performance.now();
    void backend
      .getListen(index)
      .then((sound) => {
        // The output may play something else by now, or listening is off.
        if (!on || wantedKey !== key) return;
        if (sound.status === 'ready') {
          audio.src = `/api/listen/${sound.file}`;
          audio.load();
          loadedKey = key;
          ready = true;
          afterSeek = false;
        } else if (sound.status === 'none') {
          failed = true;
        }
      })
      .catch(() => {
        // Asked again with the next step.
      })
      .finally(() => {
        asking = false;
      });
  }

  /** Compares this device's playback with the app's clock and steers it. */
  function step(): void {
    if (!on || state === null || chosen === null) return;
    const slot = state.slots[chosen];
    const key = soundKey(slot);
    if (key !== wantedKey) {
      wantedKey = key;
      failed = false;
      askedAt = 0;
      if (loadedKey !== null) dropSound();
    }
    if (key === null) {
      say(slot?.isStream ? t('listenNoStream') : t('listenNothing'));
      return;
    }
    if (failed) {
      say(t('listenFailed'));
      return;
    }
    if (!ready) {
      say(t('listenPreparing'));
      prepare(chosen, key);
      return;
    }
    if (blocked) {
      say(t('listenBlocked'));
      return;
    }
    const position = positionAt(samples, performance.now());
    if (position === null || !Number.isFinite(audio.duration)) {
      say(t('listenPreparing'));
      return;
    }
    const playing = samples[samples.length - 1]?.playing === true;
    const target = listenTarget(position, slot.offsetMs, delayMs);
    if (!playing || target < 0 || target >= audio.duration) {
      // Nothing to hear right now: wait at the place where it goes on.
      if (!audio.paused) audio.pause();
      const rest = Math.min(Math.max(target, 0), audio.duration);
      if (!audio.seeking && Math.abs(audio.currentTime - rest) > REST_TOLERANCE_S) audio.currentTime = rest;
      afterSeek = false;
      say(playing ? t('listenOutside') : t('listenPaused'));
      return;
    }
    if (audio.paused) {
      audio.playbackRate = 1;
      audio.currentTime = target + seekLead;
      afterSeek = true;
      play();
      say(t('listenStarting'));
      return;
    }
    // Still fetching after a jump: the time shown is not yet what is heard.
    if (audio.seeking || audio.readyState < HTMLMediaElement.HAVE_FUTURE_DATA) {
      say(t('listenStarting'));
      return;
    }
    const drift = audio.currentTime - target;
    if (afterSeek) seekLead = nextSeekLead(seekLead, drift);
    const action = steer(drift);
    if (action.kind === 'seek') {
      audio.playbackRate = 1;
      audio.currentTime = target + seekLead;
      afterSeek = true;
      say(t('listenStarting'));
      return;
    }
    afterSeek = false;
    if (audio.playbackRate !== action.rate) audio.playbackRate = action.rate;
    say(t('listenRunning', { drift: formatMs(drift * 1000) }));
  }

  function start(): void {
    on = true;
    blocked = false;
    samples = [];
    wantedKey = null;
    failed = false;
    // Inside the click, so that the browser lets this element play from now on.
    audio.src = SILENCE;
    play();
    void readClock();
    clockTimer = window.setInterval(() => void readClock(), CLOCK_MS);
    steerTimer = window.setInterval(step, STEER_MS);
    step();
  }

  function stop(): void {
    on = false;
    window.clearInterval(clockTimer);
    window.clearInterval(steerTimer);
    dropSound();
    wantedKey = null;
    say('');
  }

  toggle.addEventListener('click', () => {
    if (on) stop();
    else start();
    toggle.setAttribute('aria-pressed', String(on));
  });
  outputSelect.addEventListener('change', () => {
    chosen = Number(outputSelect.value);
    step();
  });
  delayInput.addEventListener('change', () => {
    delayMs = parseDelay(delayInput.value);
    delayInput.value = String(delayMs);
    try {
      localStorage.setItem(DELAY_KEY, String(delayMs));
    } catch {
      // Not being able to remember the delay is no reason to fail.
    }
  });

  return {
    render(next) {
      state = next;
      const allowed = next !== null && next.allowListening;
      panel.hidden = !allowed;
      if (!allowed || next === null) {
        if (on) {
          stop();
          toggle.setAttribute('aria-pressed', 'false');
        }
        return;
      }
      // The main output usually sounds at the computer; the phone takes another one.
      if (chosen === null || chosen >= next.slots.length) {
        const other = next.slots.findIndex((_, index) => index !== next.master);
        chosen = other === -1 ? next.master : other;
      }
      const labels = next.slots.map((_, index) => outputLabel(index));
      const signature = labels.join('\n');
      if (signature !== outputsSignature) {
        outputsSignature = signature;
        outputSelect.replaceChildren(...labels.map((label, index) => new Option(label, String(index))));
      }
      if (document.activeElement !== outputSelect && outputSelect.value !== String(chosen)) {
        outputSelect.value = String(chosen);
      }
    },
  };
}
