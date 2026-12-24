// Control panel. It holds no audio state of its own: it shows what the backend
// reports and sends every change to the backend.

import * as backend from './backend.ts';
import type { SlotIndex } from './backend.ts';
import { createFileBrowser } from './file-browser.ts';
import { deviceOptions, formatMs, formatTime, trackLabel, type DeviceOption } from './format.ts';
import type { OutputDevice, PlayerState, RemoteInfo, SlotState } from './types.ts';

const MODE_KEY = 'audio-syncer.mode';
const POLL_MS = 250;
/** Polling interval while the page is not visible. */
const POLL_HIDDEN_MS = 1000;
/** Volume changes are sent at most this often while the slider moves. */
const VOLUME_SEND_MS = 100;
/** A slider counts as "in use" for this long after its last input event. */
const SLIDER_SETTLE_MS = 600;

type Mode = 'simple' | 'expert';

function $<T extends HTMLElement>(selector: string, root: ParentNode = document): T {
  const el = root.querySelector<T>(selector);
  if (!el) throw new Error(`missing element: ${selector}`);
  return el;
}

// ---- Application state (a copy of what the backend reported last) ----

let state: PlayerState | null = null;
let devices: OutputDevice[] = [];
let remote: RemoteInfo | null = null;

let mode: Mode = 'simple';
let connectionLost = false;
/** Error of the last user action; stays until the next action succeeds. */
let actionError: string | null = null;
/** A file dialog is open. */
let picking = false;
/** Number of files that are being loaded right now. */
let loading = 0;
/** Commands that were sent but not answered yet. */
let pendingCommands = 0;
/** Counts commands, so a poll that overlapped with one can be recognised. */
let commandEpoch = 0;

// ---- Small DOM helpers that only touch the DOM when something changed ----

function setText(el: HTMLElement, text: string): void {
  if (el.textContent !== text) el.textContent = text;
}

function setAttr(el: HTMLElement, name: string, value: string): void {
  if (el.getAttribute(name) !== value) el.setAttribute(name, value);
}

const optionSignatures = new WeakMap<HTMLSelectElement, string>();

/**
 * Brings a select in line with the state. The options are rebuilt only when
 * the list changed, and the value of a focused select is left alone (an open
 * dropdown would close) unless `force` is set.
 */
function syncSelect(select: HTMLSelectElement, options: DeviceOption[], value: string, force: boolean): void {
  const signature = JSON.stringify(options);
  let rebuilt = false;
  if (optionSignatures.get(select) !== signature) {
    optionSignatures.set(select, signature);
    select.replaceChildren(...options.map((option) => new Option(option.label, option.value)));
    rebuilt = true;
  }
  if ((rebuilt || force || document.activeElement !== select) && select.value !== value) select.value = value;
}

/**
 * Tells whether the user is moving a slider right now. Focus is not a good
 * signal here: a slider keeps the focus after the mouse button is released.
 */
function trackSliderUse(input: HTMLInputElement): () => boolean {
  let held = false;
  let lastInput = Number.NEGATIVE_INFINITY;
  const release = (): void => {
    held = false;
  };
  input.addEventListener('pointerdown', () => {
    held = true;
  });
  input.addEventListener(
    'touchstart',
    () => {
      held = true;
    },
    { passive: true },
  );
  input.addEventListener('input', () => {
    lastInput = performance.now();
  });
  input.addEventListener('blur', release);
  // On window, because the pointer may be released outside the slider.
  for (const type of ['pointerup', 'mouseup', 'touchend', 'touchcancel']) window.addEventListener(type, release);
  window.addEventListener('pointercancel', (event) => {
    // A touch drag on a slider can cancel the pointer while the touch goes on.
    if (event.pointerType !== 'touch') release();
  });
  return () => held || performance.now() - lastInput < SLIDER_SETTLE_MS;
}

function throttle<T>(fn: (value: T) => void, ms: number): (value: T) => void {
  let last = Number.NEGATIVE_INFINITY;
  let timer: number | undefined;
  let latest: T;
  return (value) => {
    latest = value;
    const wait = last + ms - performance.now();
    if (wait <= 0) {
      last = performance.now();
      fn(value);
    } else if (timer === undefined) {
      timer = window.setTimeout(() => {
        timer = undefined;
        last = performance.now();
        fn(latest);
      }, wait);
    }
  };
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

// ---- Elements ----

const banner = $('#banner');
const openButton = $<HTMLButtonElement>('#open-file');
const sourceName = $('#source-name');
const offsetInput = $<HTMLInputElement>('#offset-ms');
const nudgeButtons = [...document.querySelectorAll<HTMLButtonElement>('[data-nudge]')];
const offsetResetButton = $<HTMLButtonElement>('#offset-reset');
const driftText = $('#drift');
const showVideoInput = $<HTMLInputElement>('#show-video');
const refreshDevicesButton = $<HTMLButtonElement>('#refresh-devices');
const remotePanel = $('#remote-panel');
const remoteInput = $<HTMLInputElement>('#remote-enabled');
const remoteDetails = $('#remote-details');
const remoteUrls = $<HTMLUListElement>('#remote-urls');
const remoteError = $('#remote-error');
const playButton = $<HTMLButtonElement>('#play');
const stopButton = $<HTMLButtonElement>('#stop');
const positionInput = $<HTMLInputElement>('#position');
const timeText = $('#time');

interface SlotView {
  index: SlotIndex;
  trackSelect: HTMLSelectElement;
  deviceSelect: HTMLSelectElement;
  testButton: HTMLButtonElement;
  testStatus: HTMLElement;
  fileName: HTMLElement;
  ownFileButton: HTMLButtonElement;
  /** Only output B can be emptied; output A carries the playback. */
  removeButton: HTMLButtonElement | null;
  volume: HTMLInputElement;
  volumeOut: HTMLOutputElement;
  muteButton: HTMLButtonElement;
  volumeInUse: () => boolean;
  testing: boolean;
}

function buildSlot(index: SlotIndex): SlotView {
  const template = $<HTMLTemplateElement>('#slot-template');
  const fragment = template.content.cloneNode(true) as DocumentFragment;
  const section = $('.slot', fragment);
  const letter = index === 0 ? 'A' : 'B';
  const id = (part: string): string => `slot${index}-${part}`;

  const badge = $('.badge', section);
  badge.classList.add(letter.toLowerCase());
  badge.textContent = letter;
  const title = $('.slot-title', section);
  title.textContent = `Ausgabe ${letter}`;
  title.id = id('title');
  section.setAttribute('aria-labelledby', title.id);

  const bind = (labelSelector: string, control: HTMLElement, part: string): void => {
    control.id = id(part);
    $<HTMLLabelElement>(labelSelector, section).htmlFor = control.id;
  };
  const trackSelect = $<HTMLSelectElement>('.track-select', section);
  const deviceSelect = $<HTMLSelectElement>('.device-select', section);
  const volume = $<HTMLInputElement>('.volume', section);
  bind('.track-label', trackSelect, 'track');
  bind('.device-label', deviceSelect, 'device');
  bind('.volume-label', volume, 'volume');
  const volumeOut = $<HTMLOutputElement>('.volume-out', section);
  volumeOut.htmlFor.add(volume.id);

  let removeButton: HTMLButtonElement | null = $<HTMLButtonElement>('.remove-file', section);
  if (index === 0) {
    removeButton.remove();
    removeButton = null;
  }

  const view: SlotView = {
    index,
    trackSelect,
    deviceSelect,
    testButton: $<HTMLButtonElement>('.test', section),
    testStatus: $('.test-status', section),
    fileName: $('.slot-file', section),
    ownFileButton: $<HTMLButtonElement>('.own-file', section),
    removeButton,
    volume,
    volumeOut,
    muteButton: $<HTMLButtonElement>('.mute', section),
    volumeInUse: trackSliderUse(volume),
    testing: false,
  };
  $('#slots').append(fragment);
  return view;
}

const slotViews: [SlotView, SlotView] = [buildSlot(0), buildSlot(1)];
const positionInUse = trackSliderUse(positionInput);

// ---- Rendering ----

let bannerSignature = '';

function renderBanner(): void {
  const candidates = [connectionLost ? new backend.ConnectionError().message : null, actionError, state?.notice ?? null];
  const messages = [...new Set(candidates.filter((message): message is string => !!message))];
  const signature = messages.join('\n');
  // Rewriting an unchanged alert would make screen readers announce it again.
  if (signature === bannerSignature) return;
  bannerSignature = signature;
  banner.replaceChildren(
    ...messages.map((message) => {
      const line = document.createElement('p');
      line.textContent = message;
      return line;
    }),
  );
  banner.hidden = messages.length === 0;
}

function renderSlot(view: SlotView, slot: SlotState, current: PlayerState, force: boolean): void {
  if (slot.tracks.length === 0) {
    const label = slot.path === null ? 'Keine Datei geladen' : 'Keine Tonspur gefunden';
    syncSelect(view.trackSelect, [{ value: '', label }], '', true);
    view.trackSelect.disabled = true;
  } else {
    const options = slot.tracks.map((track, index) => ({ value: String(track.id), label: trackLabel(track, index) }));
    syncSelect(view.trackSelect, options, slot.track === null ? '' : String(slot.track), force);
    view.trackSelect.disabled = false;
  }

  const inUse = [current.slots[0].device, current.slots[1].device];
  syncSelect(view.deviceSelect, deviceOptions(devices, mode === 'expert', inUse, slot.device), slot.device, force);
  view.deviceSelect.disabled = false;
  view.testButton.disabled = view.testing;

  setText(view.fileName, slot.fileName ?? slot.path ?? 'Keine Datei geladen');
  view.fileName.title = slot.path ?? '';
  view.ownFileButton.disabled = picking || loading > 0;
  if (view.removeButton) view.removeButton.disabled = slot.path === null || loading > 0;

  const volume = Math.round(slot.volume);
  if (!view.volumeInUse() && view.volume.valueAsNumber !== volume) view.volume.value = String(volume);
  setText(view.volumeOut, `${view.volumeInUse() ? view.volume.valueAsNumber : volume} %`);
  view.volume.disabled = false;
  setAttr(view.muteButton, 'aria-pressed', String(slot.muted));
  view.muteButton.disabled = false;
}

function renderTransport(current: PlayerState): void {
  const hasFile = current.slots[0].path !== null;
  playButton.disabled = !hasFile;
  stopButton.disabled = !hasFile;
  positionInput.disabled = !hasFile;
  setText(playButton, current.playing ? 'Pause' : 'Wiedergabe');

  const duration = Number.isFinite(current.duration) && current.duration > 0 ? current.duration : 0;
  const position = Math.min(Math.max(Number.isFinite(current.position) ? current.position : 0, 0), duration);
  setAttr(positionInput, 'max', String(duration));
  // Whole seconds are fine for a film; a short clip needs finer steps.
  setAttr(positionInput, 'step', duration > 120 ? '1' : '0.1');
  const scrubbing = positionInUse();
  if (!scrubbing) positionInput.value = String(position);
  const shown = scrubbing ? positionInput.valueAsNumber : position;
  setText(timeText, `${formatTime(shown)} / ${formatTime(duration)}`);
  setAttr(positionInput, 'aria-valuetext', `${formatTime(shown)} von ${formatTime(duration)}`);
}

let remoteUrlSignature = '';

function renderRemote(): void {
  remoteInput.disabled = remote === null;
  remoteInput.checked = remote?.enabled ?? false;
  const urls = remote?.enabled ? remote.urls : [];
  remoteDetails.hidden = urls.length === 0;
  const signature = urls.join('\n');
  // Rebuilding the list would drop a text selection the user just made.
  if (signature !== remoteUrlSignature) {
    remoteUrlSignature = signature;
    remoteUrls.replaceChildren(
      ...urls.map((url) => {
        const item = document.createElement('li');
        const address = document.createElement('code');
        address.textContent = url;
        item.append(address);
        return item;
      }),
    );
  }
  setText(remoteError, remote?.error ?? '');
}

/**
 * Shows the current state. Safe to call at any time and as often as needed.
 * `force` also updates controls that have the focus; it is used after a
 * command, when the backend's answer must win over what the control shows.
 */
function render(force = false): void {
  renderBanner();
  const current = state;
  const fileBusy = picking || loading > 0;
  openButton.disabled = current === null || fileBusy;
  if (current === null) return;

  setText(sourceName, loading > 0 ? 'Lade …' : (current.slots[0].fileName ?? current.slots[0].path ?? 'Keine Datei geladen'));
  sourceName.title = current.slots[0].path ?? '';
  renderSlot(slotViews[0], current.slots[0], current, force);
  renderSlot(slotViews[1], current.slots[1], current, force);

  if (force || document.activeElement !== offsetInput) {
    const offset = String(current.offsetMs);
    if (offsetInput.value !== offset) offsetInput.value = offset;
  }
  setText(driftText, `Aktuelle Abweichung: ${current.driftMs === null ? '–' : formatMs(current.driftMs)}`);
  showVideoInput.checked = current.showVideo;

  renderTransport(current);
}

// ---- Talking to the backend ----

function reportError(error: unknown): void {
  if (error instanceof backend.ConnectionError) connectionLost = true;
  else actionError = errorMessage(error);
}

/** Sends a command, shows the state it returns. Resolves to false if it failed. */
async function run(command: () => Promise<PlayerState>): Promise<boolean> {
  pendingCommands++;
  commandEpoch++;
  try {
    state = await command();
    actionError = null;
    connectionLost = false;
    return true;
  } catch (error) {
    reportError(error);
    return false;
  } finally {
    pendingCommands--;
    render(true);
  }
}

async function refreshDevices(): Promise<void> {
  refreshDevicesButton.disabled = true;
  try {
    devices = await backend.listDevices();
  } catch (error) {
    reportError(error);
  } finally {
    refreshDevicesButton.disabled = false;
    render();
  }
}

async function poll(): Promise<void> {
  const epoch = commandEpoch;
  let fresh = false;
  try {
    const next = await backend.getState();
    // An answer that overlapped with a command may predate it; the command's
    // own answer is newer, so this one is dropped.
    fresh = pendingCommands === 0 && epoch === commandEpoch;
    if (fresh) state = next;
    if (connectionLost) {
      connectionLost = false;
      // Devices may have changed, or were never loaded, while we were cut off.
      void refreshDevices();
    }
  } catch {
    connectionLost = true;
  }
  // Without a fresh state the controls stay as they are: rendering the old
  // one would briefly undo what the user just changed.
  if (fresh) render();
  else renderBanner();
  window.setTimeout(() => void poll(), document.hidden ? POLL_HIDDEN_MS : POLL_MS);
}

// ---- Mode ----

function setMode(next: Mode): void {
  mode = next;
  document.body.dataset.mode = next;
  $('#mode-simple').setAttribute('aria-pressed', String(next === 'simple'));
  $('#mode-expert').setAttribute('aria-pressed', String(next === 'expert'));
  localStorage.setItem(MODE_KEY, next);
  render();
}

$('#mode-simple').addEventListener('click', () => setMode('simple'));
$('#mode-expert').addEventListener('click', () => setMode('expert'));

// ---- Files ----

async function choosePath(): Promise<string | null> {
  picking = true;
  render();
  try {
    return await backend.pickFile();
  } catch (error) {
    reportError(error);
    return null;
  } finally {
    picking = false;
    render();
  }
}

/** Loads one file into the given outputs, one after the other. */
async function chooseAndLoad(slots: SlotIndex[]): Promise<void> {
  const path = await choosePath();
  if (path === null) return;
  loading++;
  render();
  try {
    for (const slot of slots) {
      if (!(await run(() => backend.loadFile(slot, path)))) break;
    }
  } finally {
    loading--;
    render();
  }
}

openButton.addEventListener('click', () => void chooseAndLoad([0, 1]));

// ---- Outputs ----

async function playTestTone(view: SlotView): Promise<void> {
  const device = view.deviceSelect.value;
  view.testing = true;
  view.testStatus.classList.remove('ok', 'failed');
  view.testStatus.textContent = '';
  render();
  try {
    await backend.testDevice(device);
    view.testStatus.classList.add('ok');
    view.testStatus.textContent = 'Gerät funktioniert';
  } catch (error) {
    view.testStatus.classList.add('failed');
    view.testStatus.textContent = errorMessage(error);
  } finally {
    view.testing = false;
    render();
  }
}

for (const view of slotViews) {
  const slot = view.index;

  view.trackSelect.addEventListener('change', () => {
    const track = Number(view.trackSelect.value);
    if (view.trackSelect.value !== '' && Number.isFinite(track)) void run(() => backend.setTrack(slot, track));
  });

  view.deviceSelect.addEventListener('change', () => {
    // The old test result belongs to the device that was selected before.
    view.testStatus.classList.remove('ok', 'failed');
    view.testStatus.textContent = '';
    const device = view.deviceSelect.value;
    void run(() => backend.setDevice(slot, device));
  });

  view.testButton.addEventListener('click', () => void playTestTone(view));
  view.ownFileButton.addEventListener('click', () => void chooseAndLoad([slot]));
  view.removeButton?.addEventListener('click', () => void run(() => backend.clearSlot(slot)));

  const sendVolume = throttle((volume: number) => void run(() => backend.setVolume(slot, volume)), VOLUME_SEND_MS);
  view.volume.addEventListener('input', () => {
    view.volumeOut.textContent = `${view.volume.valueAsNumber} %`;
    sendVolume(view.volume.valueAsNumber);
  });

  view.muteButton.addEventListener('click', () => {
    const muted = view.muteButton.getAttribute('aria-pressed') !== 'true';
    void run(() => backend.setMuted(slot, muted));
  });
}

// ---- Offset, picture, devices ----

function applyOffset(offsetMs: number): void {
  if (Number.isFinite(offsetMs)) void run(() => backend.setOffset(offsetMs));
}

offsetInput.addEventListener('change', () => applyOffset(offsetInput.valueAsNumber));
for (const button of nudgeButtons) {
  button.addEventListener('click', () => {
    if (state) applyOffset(state.offsetMs + Number(button.dataset.nudge));
  });
}
offsetResetButton.addEventListener('click', () => applyOffset(0));

showVideoInput.addEventListener('change', () => {
  const show = showVideoInput.checked;
  void run(() => backend.setShowVideo(show));
});

refreshDevicesButton.addEventListener('click', () => void refreshDevices());

// ---- Remote control (desktop only) ----

async function updateRemote(request: () => Promise<RemoteInfo>): Promise<void> {
  try {
    remote = await request();
  } catch (error) {
    remote = { enabled: remote?.enabled ?? false, port: remote?.port ?? 0, urls: remote?.urls ?? [], error: errorMessage(error) };
  }
  renderRemote();
}

if (backend.isDesktop) {
  remotePanel.hidden = false;
  remoteInput.addEventListener('change', () => {
    const enabled = remoteInput.checked;
    void updateRemote(() => backend.setRemote(enabled));
  });
  renderRemote();
  void updateRemote(() => backend.getRemote());
} else {
  remotePanel.remove();
  backend.setBrowserFilePicker(createFileBrowser($<HTMLDialogElement>('#file-browser')));
}

// ---- Transport ----

function togglePlay(): void {
  if (!state || playButton.disabled) return;
  void run(state.playing ? backend.pause : backend.play);
}

playButton.addEventListener('click', togglePlay);
stopButton.addEventListener('click', () => void run(backend.stop));

positionInput.addEventListener('input', () => {
  // Preview the target time while dragging; the seek itself waits for `change`.
  if (state) setText(timeText, `${formatTime(positionInput.valueAsNumber)} / ${formatTime(state.duration)}`);
});
positionInput.addEventListener('change', () => {
  const seconds = positionInput.valueAsNumber;
  if (Number.isFinite(seconds)) void run(() => backend.seek(seconds));
});

document.addEventListener('keydown', (event) => {
  if (event.code !== 'Space' || event.repeat || event.ctrlKey || event.metaKey || event.altKey) return;
  const target = event.target;
  if (target instanceof Element && target.closest('input, select, button, textarea, dialog')) return;
  event.preventDefault();
  togglePlay();
});

// ---- Start ----

setMode(localStorage.getItem(MODE_KEY) === 'expert' ? 'expert' : 'simple');
void refreshDevices();
void poll();
