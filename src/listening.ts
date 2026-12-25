// The panel "listen on this device" of the browser remote: this device plays
// what an output plays and keeps itself in step with the app. The sound comes
// as a file from the app; the logic of keeping step lives in `listen.ts`.

import * as backend from './backend.ts';
import { formatMs } from './format.ts';
import { t } from './i18n.ts';
import {
  addSample,
  isEndless,
  linkedVolume,
  listenTarget,
  playableSinks,
  nextSeekLead,
  parseDelay,
  parseVolume,
  positionAt,
  steer,
  testMelody,
  type ClockSample,
  type SinkDevice,
} from './listen.ts';
import type { PlayerState, SlotState } from './types.ts';

/** How often the app's clock is asked. */
const CLOCK_MS = 500;
/** How often the playback is compared with the clock and steered. */
const STEER_MS = 200;
/** How often a sound file that is still being written is asked for again. */
const PREPARE_MS = 300;
/** After a failure it is tried again after this long. */
const RETRY_MS = 5000;
/** The app has not answered for this long: the sign says so, and later the sound stops. */
const CLOCK_LATE_MS = 4000;
const CLOCK_LOST_MS = 15000;
/** Sound that does not begin to play for this long is fetched anew. */
const STUCK_MS = 20000;
/** A jump aims this far ahead at first; the device then shows how long it really takes. */
const FIRST_SEEK_LEAD_S = 0.15;
/** Paused, the place is only corrected when it is off by more than this. */
const REST_TOLERANCE_S = 0.05;
/** Where this device's delay is kept. */
const DELAY_KEY = 'audiosyncroute.listenDelay';
/** Where the volume and the output of this device are kept. */
const VOLUME_KEY = 'audiosyncroute.listenVolume';
const MUTE_KEY = 'audiosyncroute.listenMute';
const SINK_KEY = 'audiosyncroute.listenSink';
const FOLD_KEY = 'audiosyncroute.listenFold';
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

function stored(key: string): string {
  try {
    return localStorage.getItem(key) ?? '';
  } catch {
    // Storage can be switched off; then everything starts at its default.
    return '';
  }
}

function store(key: string, value: string): void {
  try {
    localStorage.setItem(key, value);
  } catch {
    // Not being able to remember a choice is no reason to fail.
  }
}

/** Not every browser has these, whatever the type definitions say. */
type SinkAudio = HTMLAudioElement & { setSinkId?: (id: string) => Promise<void> };
type SinkMedia = MediaDevices & { selectAudioOutput?: () => Promise<MediaDeviceInfo> };

export interface Listening {
  /** Brings the panel in line with the state; called with every state that arrives. */
  render(state: PlayerState | null): void;
}

/** How long the test button stays green after a tone that played. */
const TEST_OK_MS = 4000;

/** What the sign in the panel shows. `problem`: linked, but nothing can be heard. */
type Link = 'off' | 'connecting' | 'linked' | 'problem';
const LINK_TEXTS = { off: 'linkOff', connecting: 'linkConnecting', linked: 'linkLinked', problem: 'linkProblem' } as const;

/** What the output plays, if this device can play it too: anything with an audio track and an end. */
function soundKey(slot: SlotState | undefined): string | null {
  return slot && slot.path !== null && !isEndless(slot) && slot.track !== null ? `${slot.track}\n${slot.path}` : null;
}

export function createListening(panel: HTMLElement, outputLabel: (index: number) => string): Listening {
  const toggle = required<HTMLButtonElement>(panel, '#listen-toggle');
  const outputSelect = required<HTMLSelectElement>(panel, '#listen-output');
  const delayInput = required<HTMLInputElement>(panel, '#listen-delay');
  const volumeInput = required<HTMLInputElement>(panel, '#listen-volume');
  const volumeOut = required<HTMLElement>(panel, '#listen-volume-out');
  const muteButton = required<HTMLButtonElement>(panel, '#listen-mute');
  const testButton = required<HTMLButtonElement>(panel, '#listen-test');
  const testStatus = required<HTMLElement>(panel, '#listen-test-status');
  const sinkSelect = required<HTMLSelectElement>(panel, '#listen-sink');
  const sinksButton = required<HTMLButtonElement>(panel, '#listen-sinks');
  const sinkNote = required<HTMLElement>(panel, '#listen-sink-note');
  const fold = required<HTMLDetailsElement>(panel, '#listen-fold');
  const brief = required<HTMLElement>(panel, '#listen-brief');
  // Open the way it was left; shut for someone who has never linked.
  fold.open = stored(FOLD_KEY) === 'open';
  fold.addEventListener('toggle', () => store(FOLD_KEY, fold.open ? 'open' : 'shut'));
  const sinkInfo = required<HTMLButtonElement>(panel, '#listen-sink-info');
  /** The reason why no output can be chosen is folded out. */
  let sinkInfoOpen = false;
  const status = required<HTMLElement>(panel, '#listen-status');
  const audio = required<HTMLAudioElement>(panel, '#listen-audio');

  /** Tells this page from other browsers. No `randomUUID`: that needs a secure page. */
  const browserId = Math.random().toString(36).slice(2);
  let state: PlayerState | null = null;
  let on = false;
  /** The output listened to; null until the first state says which there are. */
  let chosen: number | null = null;
  let delayMs = parseDelay(stored(DELAY_KEY));
  delayInput.value = String(delayMs);

  /** What the sound in the element belongs to. */
  let loadedKey: string | null = null;
  /** The sound for `wantedKey` is being written or asked for. */
  let wantedKey: string | null = null;
  /** The file is there and the element has it. */
  let ready = false;
  /** There is no sound to have for `wantedKey`. */
  let failed = false;
  let failedAt = 0;
  /** When the app's clock was read last. */
  let clockAt = 0;
  /** Since when the sound should play and does not; null while all is well. */
  let stuckAt: number | null = null;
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

  /**
   * At normal speed the small corrections are done by resampling: stretching
   * in time would be heard. At any other speed the pitch has to be kept.
   */
  let keepsPitch: boolean | null = null;
  function keepPitch(keep: boolean): void {
    if (keep === keepsPitch) return;
    keepsPitch = keep;
    for (const name of ['preservesPitch', 'mozPreservesPitch', 'webkitPreservesPitch']) {
      if (name in audio) (audio as unknown as Record<string, boolean>)[name] = keep;
    }
  }
  keepPitch(false);

  /** Shows how it stands: as a sign at the top and on the button, and in words. */
  function tell(link: Link, text: string): void {
    if (status.textContent !== text) status.textContent = text;
    if (panel.dataset.link !== link) panel.dataset.link = link;
    const label = t(LINK_TEXTS[link]);
    if (brief.title !== label) {
      brief.title = label;
      brief.setAttribute('aria-label', label);
    }
  }
  tell('off', '');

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
    stuckAt = null;
  }

  /** Lets go of sound that does not play any more; the next step asks for it anew. */
  function fetchAgain(): void {
    dropSound();
    askedAt = performance.now();
  }

  // The file is gone (the app was restarted) or the connection broke off.
  audio.addEventListener('error', () => {
    if (on && ready) fetchAgain();
  });

  async function readClock(): Promise<void> {
    if (clockBusy || chosen === null) return;
    clockBusy = true;
    const sentAt = performance.now();
    try {
      const clock = await backend.getClock(chosen, browserId);
      samples = addSample(samples, { sentAt, receivedAt: performance.now(), ...clock });
      clockAt = performance.now();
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
          failedAt = performance.now();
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
    const late = performance.now() - clockAt;
    if (late > CLOCK_LATE_MS) {
      // A short gap is bridged: the clock runs on as estimated.
      if (late > CLOCK_LOST_MS && ready && !audio.paused) audio.pause();
      tell('connecting', t('listenReconnecting'));
      return;
    }
    const key = soundKey(slot);
    if (key !== wantedKey) {
      wantedKey = key;
      failed = false;
      askedAt = 0;
      if (loadedKey !== null) dropSound();
    }
    if (key === null) {
      if (slot?.path != null && isEndless(slot)) tell('problem', t('listenNoStream'));
      else tell('linked', t('listenNothing'));
      return;
    }
    if (failed && performance.now() - failedAt > RETRY_MS) failed = false;
    if (failed) {
      tell('problem', t('listenFailed'));
      return;
    }
    if (!ready) {
      tell('connecting', t('listenPreparing'));
      prepare(chosen, key);
      return;
    }
    if (blocked) {
      tell('problem', t('listenBlocked'));
      return;
    }
    followOutput();
    const position = positionAt(samples, performance.now());
    if (position === null || !Number.isFinite(audio.duration)) {
      tell('connecting', t('listenPreparing'));
      return;
    }
    const last = samples[samples.length - 1];
    const playing = last?.playing === true;
    const speed = last?.speed ?? 1;
    keepPitch(speed !== 1);
    // The device is late by the same time whatever the speed.
    const target = listenTarget(position, slot.offsetMs, delayMs * speed);
    if (!playing || target < 0 || target >= audio.duration) {
      // Nothing to hear right now: wait at the place where it goes on.
      if (!audio.paused) audio.pause();
      const rest = Math.min(Math.max(target, 0), audio.duration);
      if (!audio.seeking && Math.abs(audio.currentTime - rest) > REST_TOLERANCE_S) audio.currentTime = rest;
      afterSeek = false;
      tell('linked', playing ? t('listenOutside') : t('listenPaused'));
      return;
    }
    if (audio.paused) {
      audio.playbackRate = speed;
      audio.currentTime = target + seekLead * speed;
      afterSeek = true;
      play();
      tell('connecting', t('listenStarting'));
      return;
    }
    // Still fetching after a jump: the time shown is not yet what is heard.
    if (audio.seeking || audio.readyState < HTMLMediaElement.HAVE_FUTURE_DATA) {
      stuckAt ??= performance.now();
      if (performance.now() - stuckAt > STUCK_MS) fetchAgain();
      tell('connecting', t('listenStarting'));
      return;
    }
    stuckAt = null;
    const drift = (audio.currentTime - target) / speed;
    if (afterSeek) seekLead = nextSeekLead(seekLead, drift);
    const action = steer(drift, speed);
    if (action.kind === 'seek') {
      audio.playbackRate = speed;
      audio.currentTime = target + seekLead * speed;
      afterSeek = true;
      tell('connecting', t('listenStarting'));
      return;
    }
    afterSeek = false;
    if (audio.playbackRate !== action.rate) audio.playbackRate = action.rate;
    tell('linked', slot.muted ? t('listenMuted') : muted ? t('listenMutedHere') : t('listenRunning', { drift: formatMs(drift * 1000) }));
  }

  function start(): void {
    on = true;
    clockAt = performance.now();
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
    tell('off', '');
  }

  // Any tap lets the sound go on after the browser has stopped it.
  document.addEventListener('click', () => {
    if (!on || !blocked) return;
    blocked = false;
    step();
  });

  toggle.addEventListener('click', () => {
    if (on) stop();
    else start();
    toggle.setAttribute('aria-pressed', String(on));
  });
  outputSelect.addEventListener('change', () => {
    chosen = Number(outputSelect.value);
    step();
  });
  function setDelay(text: string): void {
    delayMs = parseDelay(text);
    delayInput.value = String(delayMs);
    store(DELAY_KEY, String(delayMs));
  }
  delayInput.addEventListener('change', () => setDelay(delayInput.value));
  for (const button of panel.querySelectorAll<HTMLButtonElement>('[data-delay]')) {
    button.addEventListener('click', () => setDelay(String(delayMs + Number(button.dataset.delay))));
  }
  required<HTMLButtonElement>(panel, '#listen-delay-reset').addEventListener('click', () => setDelay('0'));

  let muted = stored(MUTE_KEY) === 'yes';
  muteButton.setAttribute('aria-pressed', String(muted));
  muteButton.addEventListener('click', () => {
    muted = !muted;
    muteButton.setAttribute('aria-pressed', String(muted));
    store(MUTE_KEY, muted ? 'yes' : 'no');
    followOutput();
  });

  function applyVolume(percent: number): void {
    volumeOut.textContent = `${percent} %`;
    followOutput();
  }

  /** Mute and volume of the linked output apply here as well. */
  function followOutput(): void {
    const slot = chosen === null ? undefined : state?.slots[chosen];
    audio.volume = linkedVolume(volumeInput.valueAsNumber, ((slot?.volume ?? 100) * (state?.volume ?? 100)) / 100);
    // Not during the silence at the start: it must count as real playback.
    audio.muted = ready && (muted || slot?.muted === true);
  }
  volumeInput.value = String(parseVolume(stored(VOLUME_KEY)));
  applyVolume(volumeInput.valueAsNumber);
  volumeInput.addEventListener('input', () => applyVolume(volumeInput.valueAsNumber));
  volumeInput.addEventListener('change', () => store(VOLUME_KEY, volumeInput.value));

  // ---- Which of this device's outputs plays ----

  // Browsers only allow the choice on a secure page: https, or the computer itself.
  const media = navigator.mediaDevices as SinkMedia | undefined;
  const canChooseSink = window.isSecureContext && media !== undefined && 'setSinkId' in audio;
  let sinks: SinkDevice[] = [];
  /** The output in use; empty is the default. */
  let sink = '';
  let sinkFailed = false;
  let sinkSignature = '';

  /** Safe to call often: the list is only rebuilt when it or the language changed. */
  function renderSinks(): void {
    const options = [
      { id: '', label: t('listenSinkDefault') },
      ...sinks.map((device, index) => ({ id: device.deviceId, label: device.label || t('listenSinkNumber', { number: index + 1 }) })),
    ];
    const signature = JSON.stringify(options);
    if (signature !== sinkSignature) {
      sinkSignature = signature;
      sinkSelect.replaceChildren(...options.map((option) => new Option(option.label, option.id)));
      sinkSelect.value = sink;
    }
    sinkSelect.disabled = !canChooseSink;
    // Some browsers have a picker of their own; the others name the outputs only after being asked.
    const picker = media?.selectAudioOutput !== undefined;
    const unnamed = !sinks.some((device) => device.label !== '');
    sinksButton.hidden = !canChooseSink || !(picker || unnamed);
    let note = '';
    if (!window.isSecureContext) note = t('listenSinkInsecure');
    else if (!canChooseSink) note = t('listenSinkUnsupported');
    else if (sinkFailed) note = t('listenSinkFailed');
    else if (!picker && unnamed) note = t('listenSinksHint');
    if (sinkNote.textContent !== note) sinkNote.textContent = note;
    // Why nothing can be chosen is told on request, behind the "i". A failed choice is said at once.
    const onRequest = note !== '' && (!window.isSecureContext || !canChooseSink);
    sinkInfo.hidden = !onRequest;
    sinkInfo.setAttribute('aria-expanded', String(onRequest && sinkInfoOpen));
    sinkNote.hidden = note === '' || (onRequest && !sinkInfoOpen);
  }

  async function readSinks(): Promise<void> {
    if (!canChooseSink) return;
    const listed = playableSinks(await media.enumerateDevices());
    // One chosen in the browser's own picker stays, even if the list leaves it out.
    const current = sinks.find((device) => device.deviceId === sink);
    sinks = current && !listed.some((device) => device.deviceId === sink) ? [...listed, current] : listed;
    renderSinks();
  }

  async function chooseSink(id: string): Promise<void> {
    try {
      await (audio as SinkAudio).setSinkId?.(id);
      sink = id;
      sinkFailed = false;
      store(SINK_KEY, id);
    } catch {
      sinkFailed = true;
    }
    sinkSelect.value = sink;
    renderSinks();
  }

  async function askForSinks(): Promise<void> {
    if (!canChooseSink) return;
    try {
      if (media.selectAudioOutput !== undefined) {
        const picked = await media.selectAudioOutput();
        sinks = [...sinks.filter((device) => device.deviceId !== picked.deviceId), picked];
        renderSinks();
        await chooseSink(picked.deviceId);
      } else {
        // Leave to use the microphone is what makes the browser name the outputs.
        const stream = await media.getUserMedia({ audio: true });
        for (const track of stream.getTracks()) track.stop();
        await readSinks();
      }
    } catch {
      // Refused or closed: the default stays.
    }
  }

  let testTimer: number | undefined;
  let testUrl: string | null = null;

  /** Plays the melody on the chosen output at this device's own volume, linked or not. */
  async function playTest(): Promise<void> {
    window.clearTimeout(testTimer);
    testButton.classList.remove('ok', 'failed');
    testStatus.textContent = '';
    testButton.disabled = true;
    let text = t('deviceWorks');
    let worked = true;
    try {
      testUrl ??= URL.createObjectURL(new Blob([testMelody()], { type: 'audio/wav' }));
      const tone = new Audio(testUrl) as SinkAudio;
      if (sink !== '') await tone.setSinkId?.(sink);
      tone.volume = linkedVolume(volumeInput.valueAsNumber, 100);
      await tone.play();
    } catch {
      worked = false;
      text = t('listenTestFailed');
    }
    testButton.disabled = false;
    testButton.classList.add(worked ? 'ok' : 'failed');
    testButton.title = t('testResult', { result: text });
    testStatus.textContent = text;
    if (!worked) return;
    testTimer = window.setTimeout(() => {
      testButton.classList.remove('ok');
      testButton.title = t('testTone');
      testStatus.textContent = '';
    }, TEST_OK_MS);
  }
  testButton.addEventListener('click', () => void playTest());

  sinkSelect.addEventListener('change', () => void chooseSink(sinkSelect.value));
  sinksButton.addEventListener('click', () => void askForSinks());
  sinkInfo.addEventListener('click', () => {
    sinkInfoOpen = !sinkInfoOpen;
    renderSinks();
  });
  if (canChooseSink) {
    const refresh = (): void => void readSinks().catch(() => undefined);
    // An output that was plugged in or pulled.
    media.addEventListener('devicechange', refresh);
    void readSinks()
      .then(() => {
        const last = stored(SINK_KEY);
        if (sinks.some((device) => device.deviceId === last)) return chooseSink(last);
      })
      .catch(() => undefined);
  }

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
      // Also brings the sign into the language in use.
      if (!on) tell('off', '');
      renderSinks();
      const labels = next.slots.map((_, index) => outputLabel(index));
      const signature = labels.join('\n');
      if (signature !== outputsSignature) {
        outputsSignature = signature;
        outputSelect.replaceChildren(...labels.map((label, index) => new Option(label, String(index))));
      }
      if (document.activeElement !== outputSelect && outputSelect.value !== String(chosen)) {
        outputSelect.value = String(chosen);
      }
      followOutput();
    },
  };
}
