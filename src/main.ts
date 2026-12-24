// Control panel. It holds no audio state of its own: it shows what the backend
// reports and sends every change to the backend.

import * as backend from './backend.ts';
import type { SlotIndex } from './backend.ts';
import { createFileBrowser } from './file-browser.ts';
import { deviceOptions, foldedSummary, formatMs, formatTime, trackLabel, type DeviceOption } from './format.ts';
import type { OutputDevice, PlayerState, RemoteInfo, SlotState } from './types.ts';

const POLL_MS = 250;
/** Polling interval while the page is not visible. */
const POLL_HIDDEN_MS = 1000;
/** Volume changes are sent at most this often while the slider moves. */
const VOLUME_SEND_MS = 100;
/** A slider counts as "in use" for this long after its last input event. */
const SLIDER_SETTLE_MS = 600;
const VIDEO_HINT = 'Das Bild erscheint in einem eigenen Fenster auf dem Rechner.';
/** The backend never has fewer outputs than this. */
const MIN_SLOTS = 2;
/** The backend refuses to add more outputs than this. */
const MAX_SLOTS = 8;

function $<T extends HTMLElement>(selector: string, root: ParentNode = document): T {
  const el = root.querySelector<T>(selector);
  if (!el) throw new Error(`missing element: ${selector}`);
  return el;
}

// ---- Application state (a copy of what the backend reported last) ----

let state: PlayerState | null = null;
let devices: OutputDevice[] = [];
let remote: RemoteInfo | null = null;

let connectionLost = false;
/** Error of the last user action; stays until the next action succeeds. */
let actionError: string | null = null;
/** A file dialog is open. */
let picking = false;
/** Number of files that are being loaded right now. */
let loading = 0;
/** An output is being added or removed right now. */
let changingSlots = false;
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

/** Slider the pointer is holding down right now, if any. */
let heldSlider: HTMLInputElement | null = null;

function releaseSlider(): void {
  heldSlider = null;
}

// On window, because the pointer may be released outside the slider.
for (const type of ['pointerup', 'mouseup', 'touchend', 'touchcancel']) window.addEventListener(type, releaseSlider);
window.addEventListener('pointercancel', (event) => {
  // A touch drag on a slider can cancel the pointer while the touch goes on.
  if (event.pointerType !== 'touch') releaseSlider();
});

/**
 * Tells whether the user is moving a slider right now. Focus is not a good
 * signal here: a slider keeps the focus after the mouse button is released.
 */
function trackSliderUse(input: HTMLInputElement): () => boolean {
  let lastInput = Number.NEGATIVE_INFINITY;
  const hold = (): void => {
    heldSlider = input;
  };
  input.addEventListener('pointerdown', hold);
  input.addEventListener('touchstart', hold, { passive: true });
  input.addEventListener('input', () => {
    lastInput = performance.now();
  });
  input.addEventListener('blur', () => {
    if (heldSlider === input) releaseSlider();
  });
  return () => heldSlider === input || performance.now() - lastInput < SLIDER_SETTLE_MS;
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
const slotsContainer = $('#slots');
const slotTemplate = $<HTMLTemplateElement>('#slot-template');
const addSlotButton = $<HTMLButtonElement>('#add-slot');
const showVideoButton = $<HTMLButtonElement>('#show-video');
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

const positionInUse = trackSliderUse(positionInput);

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

/**
 * Lets the user choose a file and loads it, one output after the other, into
 * the given output or (without one) into all outputs in index order.
 */
async function chooseAndLoad(only?: SlotIndex): Promise<void> {
  const path = await choosePath();
  if (path === null) return;
  loading++;
  render();
  try {
    if (only !== undefined) {
      await run(() => backend.loadFile(only, path));
      return;
    }
    // Read the count anew each round: it is the backend that knows it.
    for (let slot = 0; slot < (state?.slots.length ?? MIN_SLOTS); slot++) {
      if (!(await run(() => backend.loadFile(slot, path)))) break;
    }
  } finally {
    loading--;
    render();
  }
}

// ---- Outputs ----

/**
 * One card. A view belongs to a position, not to a particular output: when an
 * output is removed the later ones move up and the last card disappears.
 */
interface SlotView {
  index: SlotIndex;
  root: HTMLElement;
  trackSelect: HTMLSelectElement;
  deviceSelect: HTMLSelectElement;
  testButton: HTMLButtonElement;
  testStatus: HTMLElement;
  fileName: HTMLElement;
  ownFileButton: HTMLButtonElement;
  /** Not on the first output: it carries the playback and cannot be emptied. */
  clearFileButton: HTMLButtonElement | null;
  /** Not on the first output. */
  removeSlotButton: HTMLButtonElement | null;
  volume: HTMLInputElement;
  volumeOut: HTMLOutputElement;
  muteButton: HTMLButtonElement;
  volumeInUse: () => boolean;
  /** Reminder, next to "Mehr", of folded-away settings that are not at their default. */
  moreNote: HTMLElement;
  /** Not on the first output: it sets the clock, the others are shifted against it. */
  offsetInput: HTMLInputElement | null;
  driftText: HTMLElement | null;
  testing: boolean;
}

const slotViews: SlotView[] = [];

function clearTestStatus(view: SlotView): void {
  view.testStatus.classList.remove('ok', 'failed');
  view.testStatus.textContent = '';
}

async function playTestTone(view: SlotView): Promise<void> {
  const device = view.deviceSelect.value;
  view.testing = true;
  clearTestStatus(view);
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

async function changeSlots(command: () => Promise<PlayerState>): Promise<boolean> {
  changingSlots = true;
  render();
  try {
    return await run(command);
  } finally {
    changingSlots = false;
    render();
  }
}

function buildSlot(index: SlotIndex): SlotView {
  const fragment = slotTemplate.content.cloneNode(true) as DocumentFragment;
  const root = $('.slot', fragment);
  const number = index + 1;
  const first = index === 0;
  const id = (part: string): string => `slot${index}-${part}`;

  const badge = $('.badge', root);
  badge.classList.add(`n${number}`);
  badge.textContent = String(number);
  const title = $('.slot-title', root);
  title.textContent = `Ausgabe ${number}`;
  title.id = id('title');
  root.setAttribute('aria-labelledby', title.id);

  const bind = (labelSelector: string, control: HTMLElement, part: string): void => {
    control.id = id(part);
    $<HTMLLabelElement>(labelSelector, root).htmlFor = control.id;
  };
  const trackSelect = $<HTMLSelectElement>('.track-select', root);
  const deviceSelect = $<HTMLSelectElement>('.device-select', root);
  const volume = $<HTMLInputElement>('.volume', root);
  const testButton = $<HTMLButtonElement>('.test', root);
  const ownFileButton = $<HTMLButtonElement>('.own-file', root);
  const muteButton = $<HTMLButtonElement>('.mute', root);
  bind('.track-label', trackSelect, 'track');
  bind('.device-label', deviceSelect, 'device');
  bind('.volume-label', volume, 'volume');
  const volumeOut = $<HTMLOutputElement>('.volume-out', root);
  volumeOut.htmlFor.add(volume.id);

  let clearFileButton: HTMLButtonElement | null = $<HTMLButtonElement>('.clear-file', root);
  let removeSlotButton: HTMLButtonElement | null = $<HTMLButtonElement>('.remove-slot', root);
  let offsetInput: HTMLInputElement | null = $<HTMLInputElement>('.offset-ms', root);
  let driftText: HTMLElement | null = $('.drift', root);
  if (first) {
    clearFileButton.remove();
    removeSlotButton.remove();
    $('.slot-offset', root).remove();
    clearFileButton = removeSlotButton = offsetInput = driftText = null;
  } else {
    $('.slot-clock', root).remove();
    bind('.offset-label', offsetInput, 'offset');
  }

  const view: SlotView = {
    index,
    root,
    trackSelect,
    deviceSelect,
    testButton,
    testStatus: $('.test-status', root),
    fileName: $('.slot-file', root),
    ownFileButton,
    clearFileButton,
    removeSlotButton,
    volume,
    volumeOut,
    muteButton,
    volumeInUse: trackSliderUse(volume),
    moreNote: $('.more-note', root),
    offsetInput,
    driftText,
    testing: false,
  };

  trackSelect.addEventListener('change', () => {
    const track = Number(trackSelect.value);
    if (trackSelect.value !== '' && Number.isFinite(track)) void run(() => backend.setTrack(index, track));
  });

  deviceSelect.addEventListener('change', () => {
    // The old test result belongs to the device that was selected before.
    clearTestStatus(view);
    const device = deviceSelect.value;
    void run(() => backend.setDevice(index, device));
  });

  testButton.addEventListener('click', () => void playTestTone(view));
  ownFileButton.addEventListener('click', () => void chooseAndLoad(index));
  clearFileButton?.addEventListener('click', () => void run(() => backend.clearSlot(index)));

  removeSlotButton?.addEventListener('click', () => {
    void changeSlots(() => backend.removeSlot(index)).then((removed) => {
      // The outputs behind the removed one moved up into these cards, so the
      // test results shown there belong to other outputs now.
      if (removed) for (const later of slotViews.slice(index)) clearTestStatus(later);
    });
  });

  const sendVolume = throttle((value: number) => void run(() => backend.setVolume(index, value)), VOLUME_SEND_MS);
  volume.addEventListener('input', () => {
    volumeOut.textContent = `${volume.valueAsNumber} %`;
    sendVolume(volume.valueAsNumber);
  });

  muteButton.addEventListener('click', () => {
    const muted = muteButton.getAttribute('aria-pressed') !== 'true';
    void run(() => backend.setMuted(index, muted));
  });

  if (offsetInput) {
    const input = offsetInput;
    const applyOffset = (offsetMs: number): void => {
      if (Number.isFinite(offsetMs)) void run(() => backend.setOffset(index, offsetMs));
    };
    input.addEventListener('change', () => applyOffset(input.valueAsNumber));
    for (const button of root.querySelectorAll<HTMLButtonElement>('[data-nudge]')) {
      button.addEventListener('click', () => {
        const slot = state?.slots[index];
        if (slot) applyOffset(slot.offsetMs + Number(button.dataset.nudge));
      });
    }
    $('.offset-reset', root).addEventListener('click', () => applyOffset(0));
  }

  slotsContainer.append(fragment);
  return view;
}

/**
 * Creates or drops cards at the end until there is one per output. Existing
 * cards are never rebuilt, so an opened "Mehr" stays open.
 */
function syncSlotViews(count: number): void {
  while (slotViews.length < count) slotViews.push(buildSlot(slotViews.length));
  while (slotViews.length > count) slotViews.pop()?.root.remove();
}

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

  const inUse = current.slots.map((other) => other.device);
  syncSelect(view.deviceSelect, deviceOptions(devices, inUse, slot.device), slot.device, force);
  view.deviceSelect.disabled = false;
  view.testButton.disabled = view.testing;

  const fileBusy = picking || loading > 0 || changingSlots;
  setText(view.fileName, slot.fileName ?? slot.path ?? 'Keine Datei geladen');
  view.fileName.title = slot.path ?? '';
  view.ownFileButton.disabled = fileBusy;
  if (view.clearFileButton) view.clearFileButton.disabled = slot.path === null || fileBusy;
  if (view.removeSlotButton) {
    // The backend keeps at least two outputs.
    view.removeSlotButton.hidden = current.slots.length <= MIN_SLOTS;
    view.removeSlotButton.disabled = fileBusy;
  }

  const volume = Math.round(slot.volume);
  if (!view.volumeInUse() && view.volume.valueAsNumber !== volume) view.volume.value = String(volume);
  setText(view.volumeOut, `${view.volumeInUse() ? view.volume.valueAsNumber : volume} %`);
  view.volume.disabled = false;
  setAttr(view.muteButton, 'aria-pressed', String(slot.muted));
  view.muteButton.disabled = false;
  setText(view.moreNote, foldedSummary(slot.muted, slot.volume));

  if (view.offsetInput && (force || document.activeElement !== view.offsetInput)) {
    const offset = String(slot.offsetMs);
    if (view.offsetInput.value !== offset) view.offsetInput.value = offset;
  }
  if (view.driftText) {
    setText(view.driftText, `Aktuelle Abweichung: ${slot.driftMs === null ? '–' : formatMs(slot.driftMs)}`);
  }
}

function renderTransport(current: PlayerState): void {
  const hasFile = current.slots[0]?.path != null;
  playButton.disabled = !hasFile;
  stopButton.disabled = !hasFile;
  positionInput.disabled = !hasFile;
  // One button for both; the style sheet shows the icon that fits the class.
  const playLabel = current.playing ? 'Pause' : 'Wiedergabe';
  playButton.classList.toggle('playing', current.playing);
  setAttr(playButton, 'aria-label', playLabel);
  setAttr(playButton, 'title', playLabel);

  const videoLabel = current.showVideo ? 'Bild ausblenden' : 'Bild anzeigen';
  showVideoButton.disabled = false;
  setAttr(showVideoButton, 'aria-pressed', String(current.showVideo));
  setAttr(showVideoButton, 'aria-label', videoLabel);
  setAttr(showVideoButton, 'title', `${videoLabel}. ${VIDEO_HINT}`);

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
  const fileBusy = picking || loading > 0 || changingSlots;
  openButton.disabled = current === null || fileBusy;
  if (current === null) return;

  const first = current.slots[0];
  setText(sourceName, loading > 0 ? 'Lade …' : (first?.fileName ?? first?.path ?? 'Keine Datei geladen'));
  sourceName.title = first?.path ?? '';

  syncSlotViews(current.slots.length);
  current.slots.forEach((slot, index) => renderSlot(slotViews[index], slot, current, force));

  addSlotButton.hidden = current.slots.length >= MAX_SLOTS;
  addSlotButton.disabled = fileBusy;

  renderTransport(current);
}

// ---- Source, outputs, picture, devices ----

openButton.addEventListener('click', () => void chooseAndLoad());

addSlotButton.addEventListener('click', () => void changeSlots(backend.addSlot));

showVideoButton.addEventListener('click', () => {
  if (!state) return;
  const show = !state.showVideo;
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
  if (target instanceof Element && target.closest('input, select, button, textarea, summary, dialog')) return;
  event.preventDefault();
  togglePlay();
});

// ---- Start ----

// Two cards from the start, so the page does not jump when the first state arrives.
syncSlotViews(MIN_SLOTS);
void refreshDevices();
void poll();
