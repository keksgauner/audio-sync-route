// Control panel. It holds no audio state of its own: it shows what the backend
// reports and sends every change to the backend.

import { setUpTheme } from './theme.ts';
import { saidInPicture, sayInPicture, showConnection } from './connection.ts';
import { createSyncGraph } from './sync-graph.ts';
import { addressChoices, parsePort, reachHint } from './remote.ts';
import * as backend from './backend.ts';
import type { SlotIndex } from './backend.ts';
import { createFileBrowser } from './file-browser.ts';
import {
  NO_DEVICE,
  deviceOptions,
  formatMs,
  formatTime,
  timeReadout,
  trackLabel,
  type DeviceOption,
} from './format.ts';
import {
  MAX_OUTPUTS,
  MIN_OUTPUTS,
  droppedText,
  limitSources,
  planLoads,
  planOutputs,
  progressText,
  sortByFileName,
} from './sources.ts';
import { getLanguage, isLanguage, locale, setLanguage, t, translatePage, type Language } from './i18n.ts';
import { SPEEDS, heightChoices, pictureSource } from './listen.ts';
import { createBrowserPicture, pictureViewText } from './browser-picture.ts';
import { controlTakenBefore, rememberControl } from './control.ts';
import { messageLine } from './protected.ts';
import { createIdlePicture } from './idle-picture.ts';
import { canFillScreen, createPictureControls, hideWhenIdle, toggleFullscreen } from './picture-controls.ts';
import { linkPictureWindows, MAX_PICTURE_WINDOWS } from './picture-link.ts';
import { toolNewsText, updateTexts } from './updates.ts';
import { createListening } from './listening.ts';
import { createLogView } from './log-view.ts';
import { createPool, currentChoice, parseChoice, poolChoices, poolMatches, queuePlace, type DropTarget, type PoolPick } from './pool.ts';
import { createCutDialog } from './cut-dialog.ts';
import { createGainDialog } from './gain-dialog.ts';
import { createInfoDialog } from './info-dialog.ts';
import { createStreamDialog } from './stream-dialog.ts';
import {
  MAX_SCALE,
  clampStartMs,
  clipBox,
  draggedStartMs,
  fitScale,
  followScroll,
  formatStart,
  formatTick,
  layoutWidth,
  msToSeconds,
  secondsToMs,
  startInputValue,
  startLimitMs,
  tickSpacing,
  ticksBetween,
  timeToX,
  visibleRange,
  xToTime,
  zoomAt,
  overviewScroll,
  overviewWindow,
  clampScale,
  type ClipSpan,
  type Layout,
  type TimeRange,
} from './timeline.ts';
import type { AppInfo, OutputDevice, PlayerState, RemoteInfo, SlotState, ToolOptions, ToolOrigin, Tools, ToolsNews, Update } from './types.ts';
import { columnHeights, decodePeaks, visiblePart } from './waveform.ts';

const POLL_MS = 250;
/** Polling interval while the page is not visible. */
const POLL_HIDDEN_MS = 1000;
/** Volume changes are sent at most this often while the slider moves. */
const VOLUME_SEND_MS = 100;
/** A slider counts as "in use" for this long after its last input event. */
const SLIDER_SETTLE_MS = 600;
/** A press on a clip becomes a drag once the pointer moved this many pixels. */
const DRAG_THRESHOLD_PX = 3;
/** Step of the arrow keys on a clip and of the "±10 ms" buttons; Shift multiplies by ten. */
const NUDGE_MS = 10;
/** Ticks are drawn this far beyond the visible part, so scrolling shows no gap. */
const TICK_OVERSCAN_PX = 300;
/** Room one character of a ruler label takes, and the gap before the label. */
const TICK_CHAR_PX = 7;
const TICK_LABEL_GAP_PX = 5;
/** After the user scrolled the timeline, playback does not scroll it for this long. */
const MANUAL_SCROLL_PAUSE_MS = 2500;
/** Free room before the first and after the last moment of the lanes. */
const LANE_PAD_PX = 12;
/** Between two polls the playhead is moved on by the clock, but never further than this. */
const MAX_EXTRAPOLATION_S = 0.5;

function $<T extends Element = HTMLElement>(selector: string, root: ParentNode = document): T {
  const el = root.querySelector<T>(selector);
  if (!el) throw new Error(`missing element: ${selector}`);
  return el;
}

// ---- Application state (a copy of what the backend reported last) ----

let state: PlayerState | null = null;
/** When `state` arrived, to move the playhead smoothly between polls. */
let stateAt = 0;
let devices: OutputDevice[] = [];
let remote: RemoteInfo | null = null;

/** Which of the two views fills the main area. */
let shownView: 'playback' | 'settings' = 'playback';

let connectionLost = false;
/** When the app answered last (`Date.now()`, which also counts while the device sleeps). */
let lastContact = Date.now();
/** Error of the last user action; stays until the next action succeeds. */
let actionError: string | null = null;
/** Note about the sources opened last (some were left out); stays until the next opening. */
let sourceNotice: string | null = null;
/** A dialog that asks for files or addresses is open. */
let picking = false;
/** What is being loaded right now, as shown to the user; null while nothing is. */
let progress: string | null = null;
/** Whether a playlist is being read; that is told beside the pool, where its videos go. */
let readingPlaylist = false;
/** An output is being added or removed right now. */
let changingSlots = false;
/** Commands that were sent but not answered yet. */
let pendingCommands = 0;
/** Counts commands, so a poll that overlapped with one can be recognised. */
let commandEpoch = 0;

const syncGraph = createSyncGraph($('#sync-panel'), $('#sync-list'), $<HTMLSelectElement>('#sync-view'));

function setState(next: PlayerState): void {
  state = next;
  stateAt = performance.now();
  syncGraph.add(next, stateAt);
  // The app has one language for all; this page follows it.
  if (isLanguage(next.language) && next.language !== getLanguage()) applyLanguage(next.language);
}

/** Sources cannot be opened, changed or removed while something of the kind is going on. */
function sourcesBusy(): boolean {
  return picking || progress !== null || readingPlaylist || changingSlots;
}

// ---- Small DOM helpers that only touch the DOM when something changed ----

function setText(el: HTMLElement, text: string): void {
  if (el.textContent !== text) el.textContent = text;
}

function setAttr(el: Element, name: string, value: string): void {
  if (el.getAttribute(name) !== value) el.setAttribute(name, value);
}

function setStyle(el: HTMLElement, property: string, value: string): void {
  if (el.style.getPropertyValue(property) !== value) el.style.setProperty(property, value);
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
    select.replaceChildren(
      ...options.map((option) => {
        const element = new Option(option.label, option.value);
        element.disabled = option.disabled === true;
        return element;
      }),
    );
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

/** Captures the pointer so a drag goes on outside the element. */
function capturePointer(el: HTMLElement, pointerId: number): void {
  try {
    el.setPointerCapture(pointerId);
  } catch {
    // The pointer is already gone; the drag then simply ends with the next event.
  }
}

function releasePointer(el: HTMLElement, pointerId: number): void {
  if (el.hasPointerCapture(pointerId)) el.releasePointerCapture(pointerId);
}

// ---- Elements ----

const banner = $('#banner');
const connectionBadge = $('#connection');
const pictureConnection = $('#picture-connection');
const connectionInPicture = $<HTMLInputElement>('#connection-in-picture');
$('#connection-setting').hidden = backend.isDesktop;
connectionInPicture.checked = saidInPicture();
connectionInPicture.addEventListener('change', () => {
  sayInPicture(connectionInPicture.checked);
  renderConnection();
});
const settingsToggle = $<HTMLButtonElement>('#settings-toggle');
const settingsBack = $<HTMLButtonElement>('#settings-back');
const playbackView = $('#view-playback');
const settingsView = $('#view-settings');
const sourcePanel = $('#source-panel');
/** Set when the pages are built, from package.json. */
const openMenu = $<HTMLDetailsElement>('#open-menu');
const openSummary = $('#open-summary');
const pictureBox = $('#picture');
const picturePanel = $('#picture-panel');
const detachButton = $<HTMLButtonElement>('#detach-picture');
const fillScreenButton = $<HTMLButtonElement>('#fill-screen');
const hidePictureButton = $<HTMLButtonElement>('#hide-picture');
const pictureTiles = $('#picture-tiles');
const pictureNote = $('#picture-note');
const downloadBox = $('#download');
const downloadText = $('#download-text');
const downloadBar = $<HTMLProgressElement>('#download-bar');
const downloadCancel = $<HTMLButtonElement>('#download-cancel');
const mediaSetting = $('#media-setting');
const maxSoundSelect = $<HTMLSelectElement>('#max-sound');
const setupMenu = $<HTMLDetailsElement>('#setup-menu');
const setupSummary = $('#setup-summary');
const resetButton = $<HTMLButtonElement>('#reset-all');
const resetLabel = $('#reset-all-label');
const saveSetupButton = $<HTMLButtonElement>('#save-setup');
const loadSetupButton = $<HTMLButtonElement>('#load-setup');
/** Timer that takes the green light off the save button again. */
let savedTimer: number | undefined;
const languageSetting = $('#language-setting');
setUpTheme($<HTMLSelectElement>('#theme'));
const languageInput = $<HTMLSelectElement>('#language');
const allowListeningInput = $<HTMLInputElement>('#allow-listening');
const allowPictureInput = $<HTMLInputElement>('#allow-picture');
const allowControlInput = $<HTMLInputElement>('#allow-control');
const allowUploadInput = $<HTMLInputElement>('#allow-upload');
const poolPanel = $('#pool-panel');
const poolEmpty = $('#pool-empty');
const maxUploadSelect = $<HTMLSelectElement>('#max-upload');
const uploadFiles = $<HTMLInputElement>('#pool-upload-files');
const uploadBox = $('#upload');
const uploadFailed = $('#upload-failed');
const uploadText = $('#upload-text');
const uploadBar = $<HTMLProgressElement>('#upload-bar');
const uploadCancel = $<HTMLButtonElement>('#upload-cancel');
const timelineFoot = $('.timeline-foot');
const showWaveformInput = $<HTMLInputElement>('#show-waveform');
const transportBar = $('.transport');
// Messages pop up right above it, however many lines it takes.
new ResizeObserver(() => document.documentElement.style.setProperty('--transport-height', `${transportBar.offsetHeight}px`)).observe(transportBar);
const openFilmButton = $<HTMLButtonElement>('#open-film');
const openFilesButton = $<HTMLButtonElement>('#open-files');
const openStreamButton = $<HTMLButtonElement>('#open-stream');
const sourceBusy = $('#source-busy');
const sourceName = $('#source-name');
const sourceStreamTag = $('#source-stream');
const sourceLiveTag = $('#source-live');
const scroller = $('#tl-scroll');
const grid = $('#tl-grid');
const ruler = $('#tl-ruler');
const gridlines = $('#tl-gridlines');
const playhead = $('#tl-playhead');
const zoomOutButton = $<HTMLButtonElement>('#zoom-out');
const zoomInButton = $<HTMLButtonElement>('#zoom-in');
const zoomFitButton = $<HTMLButtonElement>('#zoom-fit');
const overview = $('#overview');
const overviewFrame = $('#overview-window');
const overviewPlayhead = $('#overview-playhead');
const slotTemplate = $<HTMLTemplateElement>('#slot-template');
const addSlotButton = $<HTMLButtonElement>('#add-slot');
const remoteSetting = $('#remote-setting');
const remoteInput = $<HTMLInputElement>('#remote-enabled');
const remoteDetails = $('#remote-details');
const remoteAddress = $<HTMLSelectElement>('#remote-address');
const remotePort = $<HTMLInputElement>('#remote-port');
const remoteReach = $('#remote-reach');
const remoteUrls = $<HTMLUListElement>('#remote-urls');
const remoteError = $('#remote-error');
const remoteHttps = $<HTMLInputElement>('#remote-https');
const remoteLogin = $<HTMLInputElement>('#remote-login');
const remoteNoLogin = $('#remote-no-login');
const loginForm = $<HTMLFormElement>('#login-form');
const loginUser = $<HTMLInputElement>('#login-user');
const loginPassword = $<HTMLInputElement>('#login-password');
const loginPlain = $('#login-plain');
/** The login was ticked, but there is no password yet: it applies once one is saved. */
let loginWanted = false;
const certificateBox = $('#certificate');
const certificateSource = $<HTMLSelectElement>('#certificate-source');
const certificateForm = $<HTMLFormElement>('#certificate-form');
const certificateFile = $<HTMLInputElement>('#certificate-file');
const keyFile = $<HTMLInputElement>('#key-file');
/** "Own files" is chosen but not saved yet. */
let ownFilesWanted = false;
/** The files last shown in the fields, so that typing is not overwritten. */
let certificateSignature: string | null = null;

const toolsSetting = $('#tools-setting');
const mpvStatus = $('#mpv-status');
const mpvMissing = $('#mpv-missing');
const fetchMpvButton = $<HTMLButtonElement>('#fetch-mpv');
const removeMpvButton = $<HTMLButtonElement>('#remove-mpv');
const mpvOrigin = $<HTMLSelectElement>('#mpv-origin');
const ytdlpOrigin = $<HTMLSelectElement>('#ytdlp-origin');
const ownMpvButton = $<HTMLButtonElement>('#own-mpv');
const ownYtdlpButton = $<HTMLButtonElement>('#own-ytdlp');
const ytdlpStatus = $('#ytdlp-status');
const ytdlpMissing = $('#ytdlp-missing');
const fetchYtdlpButton = $<HTMLButtonElement>('#fetch-ytdlp');
const removeYtdlpButton = $<HTMLButtonElement>('#remove-ytdlp');
const toolsError = $('#tools-error');
/** What went wrong with one program stands right below it. */
const toolErrors = { mpv: $('#mpv-error'), ytdlp: $('#ytdlp-error') };
const mpvNews = $('#mpv-news');
const ytdlpNews = $('#ytdlp-news');
const checkToolButtons = [$<HTMLButtonElement>('#check-mpv'), $<HTMLButtonElement>('#check-ytdlp')];
/** What the last look for newer programs found; null before one. */
let toolsNews: ToolsNews | null = null;
let toolsLooking = false;
/** Null until the programs have been looked for. */
let tools: Tools | null = null;
/** Which program is being fetched right now. */
let fetching: 'mpv' | 'ytdlp' | null = null;

const appVersion = $('#app-version');
const updatesBox = $('#updates');
const checkUpdatesInput = $<HTMLInputElement>('#check-updates');
const previewUpdatesInput = $<HTMLInputElement>('#preview-updates');
const checkUpdateButton = $<HTMLButtonElement>('#check-update');
const updateStatus = $('#update-status');
const updateProgressBar = $<HTMLProgressElement>('#update-progress');
const openProjectButton = $<HTMLButtonElement>('#open-project');
const openUpdateButton = $<HTMLButtonElement>('#open-update');
const installUpdateButton = $<HTMLButtonElement>('#install-update');
const noticeInstallButton = $<HTMLButtonElement>('#update-notice-install');
const updateNotice = $('#update-notice');
const updateNoticeText = $('#update-notice-text');
let appInfo: AppInfo | null = null;
let update: Update | null = null;
let updateLooking = false;
let updateError = '';
/** Percent of the new version downloaded; null while none is being installed. */
let updateProgress: number | null = null;
/** The notice at the top was closed; the settings still tell the news. */
let updateNoticeClosed = false;
const playButton = $<HTMLButtonElement>('#play');
const stopButton = $<HTMLButtonElement>('#stop');
const positionInput = $<HTMLInputElement>('#position');
const skipBackButton = $<HTMLButtonElement>('#skip-back');
const skipAheadButton = $<HTMLButtonElement>('#skip-ahead');
const generalVolume = $<HTMLInputElement>('#general-volume');
const generalVolumeOut = $('#general-volume-out');
const speedSelect = $<HTMLSelectElement>('#speed');
const qualitySelect = $<HTMLSelectElement>('#quality');
const maxHeightSelect = $<HTMLSelectElement>('#max-height');
const timeText = $('#time');
const liveTag = $('#live-tag');

const streamDialog = createStreamDialog($<HTMLDialogElement>('#stream-dialog'));
/** Only in the browser: the window sits at the computer, whose devices the outputs use already. */
const pictureVideo = $<HTMLVideoElement>('#picture-video');
const browserPicture = backend.isDesktop ? null : createBrowserPicture(pictureVideo, () => render(), () => fillScreen());
const listening = backend.isDesktop ? null : createListening($('#listen-panel'), (index) => outputLabel(index));

const positionInUse = trackSliderUse(positionInput);
const generalVolumeInUse = trackSliderUse(generalVolume);

// ---- Talking to the backend ----

function reportError(error: unknown): void {
  if (error instanceof backend.ConnectionError) connectionLost = true;
  else actionError = errorMessage(error);
}

// ---- Who steers: the computer always, a browser only once it is told to ----

const controlBar = $('#control-bar');
const controlText = $('#control-text');
const controlToggle = $<HTMLButtonElement>('#control-toggle');

let controlTaken = controlTakenBefore();

function controlling(): boolean {
  return backend.isDesktop || (controlTaken && state?.allowControl === true);
}

function setControl(taken: boolean): void {
  controlTaken = taken;
  rememberControl(taken);
  render();
}
controlToggle.addEventListener('click', () => setControl(!controlTaken));

/** Tells who steers, and keeps the controls out of reach of a browser that does not. */
function renderControl(current: PlayerState | null): void {
  if (backend.isDesktop) return;
  const allowed = current?.allowControl === true;
  const active = controlling();
  // Who steers is told by the button and its colour; words only where there is no button.
  setText(controlText, allowed ? '' : t('controlLocked'));
  controlToggle.hidden = !allowed;
  setText(controlToggle, t(active ? 'controlGive' : 'controlTake'));
  setAttr(controlToggle, 'title', t(active ? 'controlOn' : 'controlOff'));
  setAttr(controlToggle, 'aria-pressed', String(active));
  controlBar.hidden = current === null;
  const controls = [sourcePanel, poolPanel, queueBox, ruler, addSlotButton, downloadCancel, ...transportBar.querySelectorAll<HTMLElement>('button, input, select')];
  for (const view of slotViews) controls.push(view.header, view.lane);
  for (const el of controls) if (el.inert === active) el.inert = !active;
}

/**
 * Sends a command, shows the state it returns. Resolves to false if it failed.
 *
 * `slow` is for commands that open a source: a stream can take half a minute.
 * Polling then goes on as usual, so the position keeps moving and the other
 * controls keep working; only a poll that overlaps with the answer is dropped.
 */
async function run(command: () => Promise<PlayerState>, slow = false): Promise<boolean> {
  if (!controlling()) return false;
  if (!slow) {
    pendingCommands++;
    commandEpoch++;
  }
  try {
    const next = await command();
    if (slow) commandEpoch++;
    setState(next);
    actionError = null;
    connectionLost = false;
    lastContact = Date.now();
    return true;
  } catch (error) {
    reportError(error);
    return false;
  } finally {
    if (!slow) pendingCommands--;
    render(true);
  }
}

/** Set while the list of devices is being read. */
let refreshingDevices = false;

async function refreshDevices(): Promise<void> {
  if (refreshingDevices) return;
  refreshingDevices = true;
  render();
  try {
    devices = await backend.listDevices();
  } catch (error) {
    reportError(error);
  } finally {
    refreshingDevices = false;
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
    if (fresh) setState(next);
    lastContact = Date.now();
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

// ---- Opening sources ----

/** Shows a dialog that asks for files or addresses. Resolves to null if it was cancelled or failed. */
async function ask<T>(dialog: () => Promise<T | null>): Promise<T | null> {
  if (sourcesBusy()) return null;
  picking = true;
  render();
  try {
    return await dialog();
  } catch (error) {
    reportError(error);
    return null;
  } finally {
    picking = false;
    render();
  }
}

/** The output that sets the clock and shows the picture. */
function mainSlot(current: PlayerState | null): SlotState | undefined {
  return current?.slots[current.master];
}

/** An output's number, used until the user names it. */
function numberLabel(index: SlotIndex): string {
  return t('output', { number: index + 1 });
}

/** What to call an output: its name, or else its number. */
function outputLabel(index: SlotIndex): string {
  return state?.slots[index]?.name ?? numberLabel(index);
}

function load(slot: SlotIndex, source: string): Promise<boolean> {
  return run(() => backend.loadFile(slot, source), true);
}

/**
 * Opens the chosen sources. One source goes to all outputs there are. Several
 * go to one output each: outputs are first added or removed until there is
 * one per source. Stops at the first failure and keeps what was loaded.
 */
async function openSources(chosen: string[] | null): Promise<void> {
  if (chosen === null || chosen.length === 0 || state === null || sourcesBusy()) return;
  const { sources, dropped } = limitSources(chosen);
  sourceNotice = dropped > 0 ? droppedText(dropped) : null;
  progress = t('preparingOutputs');
  render();
  try {
    const plan = planOutputs(state.slots.length, sources.length, state.master);
    for (const index of plan.remove) {
      if (!(await run(() => backend.removeSlot(index)))) return;
    }
    for (let added = 0; added < plan.add; added++) {
      if (!(await run(() => backend.addSlot(true), true))) return;
    }
    // The backend knows how many outputs there are now.
    const steps = planLoads(state?.slots.length ?? MIN_OUTPUTS, sources, state?.master ?? 0);
    for (const [index, step] of steps.entries()) {
      progress = progressText(index, steps.length);
      render();
      if (!(await load(step.slot, step.source))) return;
    }
  } finally {
    progress = null;
    render();
  }
}

// ---- The pool ----

/** Lets an output play a track of the pool; `new` adds an output for it. */
async function assignPick(pick: PoolPick, target: number | 'new'): Promise<void> {
  if (state === null || sourcesBusy()) return;
  let slot: SlotIndex;
  if (target === 'new') {
    slot = state.slots.length;
    if (!(await changeSlots(() => backend.addSlot(true)))) return;
  } else {
    slot = target;
  }
  progress = t('loadingOutput', { name: outputLabel(slot) });
  render();
  try {
    await run(() => backend.assignFromPool(slot, pick.item, pick.track), true);
  } finally {
    progress = null;
    render();
  }
}

/** The queue or the output whose row lies at this point, or the bar below for a new one. */
function dropTargetAt(x: number, y: number, pick: PoolPick): DropTarget | null {
  const over = (el: Element): boolean => {
    const box = el.getBoundingClientRect();
    return x >= box.left && x <= box.right && y >= box.top && y <= box.bottom;
  };
  // Lanes reach beyond the visible part when zoomed in, and the bar at the bottom covers what is below it.
  if (over(transportBar)) return null;
  if (over(queueBox)) {
    // What has no end never lets the next one have its turn.
    const duration = state?.pool.find((item) => item.id === pick.item)?.duration ?? 0;
    return duration > 0 ? { queueAt: queuePlace(y, [...queueList.children].map((el) => el.getBoundingClientRect())) } : null;
  }
  if (sourcesBusy()) return null;
  if (over(scroller)) return slotViews.find((view) => over(view.header) || over(view.lane))?.index ?? null;
  return over(timelineFoot) && !addSlotButton.hidden ? 'new' : null;
}

const cutDialog = createCutDialog($<HTMLDialogElement>('#cut-dialog'), (item, start, end) => void run(() => backend.setClip(item, start, end)));

const gainDialog = createGainDialog($<HTMLDialogElement>('#gain-dialog'), (item, gain) => run(() => backend.setGain(item, gain)));
const infoDialog = createInfoDialog($<HTMLDialogElement>('#info-dialog'));

const pool = createPool($<HTMLUListElement>('#pool-list'), $<HTMLTemplateElement>('#bin-icon'), {
  remove: (item) => void run(() => backend.removeFromPool(item)),
  openProtected,
  queue: (item) => void run(() => backend.setQueue([...(state?.queue ?? []), item])),
  cut: (item) => cutDialog.open(item),
  adjust: (item) => gainDialog.open(item),
  // Not the entry as it was when its row was built: the download goes on.
  tell: (item) => infoDialog.open(state?.pool.find((entry) => entry.id === item.id) ?? item),
  retry: (item) => {
    // What was to play right away does so once it opens after all.
    if (item.status === 'failed' && state?.slots.every((slot) => slot.path === null)) void openSources([item.path]);
    else void run(() => backend.retryPoolItem(item.id), true);
  },
  drop: (pick, target) => {
    if (typeof target === 'object') {
      const queue = [...(state?.queue ?? [])];
      queue.splice(target.queueAt, 0, pick.item);
      void run(() => backend.setQueue(queue));
    } else void assignPick(pick, target);
  },
  targetAt: dropTargetAt,
  mark: (target) => {
    for (const view of slotViews) {
      for (const cell of [view.header, view.lane]) cell.classList.toggle('pool-target', view.index === target);
    }
    timelineFoot.classList.toggle('pool-target', target === 'new');
    const place = target !== null && typeof target === 'object' ? target.queueAt : null;
    queueBox.classList.toggle('pool-target', place !== null);
    [...queueList.children].forEach((el, index, all) => {
      el.classList.toggle('drop-before', index === place);
      el.classList.toggle('drop-after', index === all.length - 1 && place === all.length);
    });
  },
  bottom: () => lowerEdge(),
});

// ---- The queue and playlists ----

const queueBox = $('#queue');
const queueList = $<HTMLOListElement>('#queue-list');
const queueNext = $<HTMLButtonElement>('#queue-next');
queueNext.addEventListener('click', () => void run(backend.nextTitle));
let queueSignature = '';

/** Above the queue: the title the main output plays, and how long it still takes. */
function renderPlayingNow(current: PlayerState): void {
  const main = current.slots[current.master];
  const box = $('#queue-now');
  box.hidden = !main || main.path === null;
  if (box.hidden) return;
  box.classList.toggle('playing', current.playing);
  setText($('#queue-now-label'), t(current.playing ? 'queuePlaying' : 'queuePaused'));
  const name = $('#queue-now-name');
  setText(name, sourceLabel(main));
  name.title = main.path ?? '';
}

/** The queue beside the pool: each entry with its place, and buttons to move it or take it out. */
function renderQueue(current: PlayerState): void {
  renderPlayingNow(current);
  queueNext.disabled = current.queue.length === 0 || sourcesBusy();
  const names = current.queue.map((id) => current.pool.find((item) => item.id === id));
  const signature = JSON.stringify([getLanguage(), current.queue, names.map((item) => [item?.fileName, item?.duration])]);
  if (signature === queueSignature) return;
  queueSignature = signature;
  const button = (text: string, label: string, disabled: boolean, next: () => number[]): HTMLButtonElement => {
    const el = document.createElement('button');
    el.type = 'button';
    el.className = 'pool-remove';
    el.textContent = text;
    el.title = label;
    el.setAttribute('aria-label', label);
    el.disabled = disabled;
    el.addEventListener('click', () => void run(() => backend.setQueue(next())));
    return el;
  };
  const swapped = (a: number, b: number): number[] => {
    const queue = [...(state?.queue ?? [])];
    [queue[a], queue[b]] = [queue[b], queue[a]];
    return queue;
  };
  // The button pressed is made anew; the keyboard stays where it was.
  const buttons = (): HTMLButtonElement[] => [...queueList.querySelectorAll('button')];
  const focused = buttons().findIndex((el) => el === document.activeElement);
  queueList.replaceChildren(
    ...current.queue.map((_, index) => {
      const item = names[index];
      const name = item?.fileName ?? '?';
      const li = document.createElement('li');
      li.className = 'queue-item';
      const title = document.createElement('span');
      title.className = 'pool-name';
      title.textContent = name;
      title.title = item?.path ?? '';
      li.append(title);
      if (item?.duration != null && item.duration > 0) {
        const time = document.createElement('span');
        time.className = 'pool-time';
        time.textContent = formatTime(item.duration);
        li.append(time);
      }
      li.append(
        button('↑', t('queueEarlier', { name }), index === 0, () => swapped(index, index - 1)),
        button('↓', t('queueLater', { name }), index === current.queue.length - 1, () => swapped(index, index + 1)),
        button('×', t('queueRemove', { name }), false, () => (state?.queue ?? []).filter((_, at) => at !== index)),
      );
      return li;
    }),
  );
  if (focused >= 0) buttons()[Math.min(focused, buttons().length - 1)]?.focus();
}

/** As many videos as a playlist can bring at once. */
const PLAYLIST_MAX = 200;
/** Only addresses that look like a list are asked about: the answer takes seconds. */
const PLAYLIST_ADDRESS = /[?&]list=|playlist|\/sets\/|\/album\//i;
/** These are streams, whatever they are called: `playlist.m3u8`. */
const STREAM_LIST = /\.(m3u8?|pls|mpd)([?#]|$)/i;
const playlistDialog = $<HTMLDialogElement>('#playlist-dialog');
const playlistCount = $<HTMLInputElement>('#playlist-count');

/** Asks how many of the `found` videos to take. Null if cancelled. */
function askPlaylistCount(found: number): Promise<number | null> {
  return new Promise((resolve) => {
    let chosen: number | null = null;
    setText($('#playlist-text'), t(found >= PLAYLIST_MAX ? 'playlistTextMore' : 'playlistText', { count: found }));
    playlistCount.max = String(found);
    playlistCount.value = String(Math.min(found, 10));
    const form = $<HTMLFormElement>('#playlist-form');
    const submit = (event: Event): void => {
      event.preventDefault();
      const count = Math.round(Number(playlistCount.value));
      if (!(count >= 1)) return;
      chosen = Math.min(count, found);
      playlistDialog.close();
    };
    const cancel = (): void => playlistDialog.close();
    form.addEventListener('submit', submit);
    $('#playlist-cancel').addEventListener('click', cancel);
    playlistDialog.addEventListener(
      'close',
      () => {
        form.removeEventListener('submit', submit);
        $('#playlist-cancel').removeEventListener('click', cancel);
        resolve(chosen);
      },
      { once: true },
    );
    playlistDialog.showModal();
    playlistCount.select();
  });
}

/** The videos to take of the playlist at `address`; empty if it is none, null if cancelled. */
async function playlistOf(address: string): Promise<string[] | null> {
  if (!PLAYLIST_ADDRESS.test(address) || STREAM_LIST.test(address)) return [];
  readingPlaylist = true;
  render();
  let entries: string[] = [];
  try {
    entries = await backend.playlist(address, PLAYLIST_MAX);
  } catch {
    // Opened as a single address, which says what is wrong with it.
  } finally {
    readingPlaylist = false;
    render();
  }
  if (entries.length < 2) return [];
  // No more than the pool still takes.
  const room = Math.max(1, PLAYLIST_MAX - (state?.pool.length ?? 0));
  const count = await askPlaylistCount(entries.length);
  return count === null ? null : entries.slice(0, Math.min(count, room));
}

/** Adds addresses. The videos of a playlist also go into the queue, in their order. */
async function addAddresses(addresses: string[] | null): Promise<void> {
  if (addresses === null || state === null || !controlling()) return;
  const all: string[] = [];
  const listed = new Set<string>();
  for (const address of addresses) {
    const entries = await playlistOf(address);
    if (entries === null) return;
    if (entries.length === 0) all.push(address);
    for (const entry of entries) {
      all.push(entry);
      listed.add(entry);
    }
  }
  if (listed.size === 0) return addSources(all);
  let rest = all;
  if (state.slots.every((slot) => slot.path === null)) {
    await openSources([all[0]]);
    rest = all.slice(1);
  }
  if (rest.length === 0 || !(await run(() => backend.addToPool(rest)))) return;
  const ids = rest.filter((source) => listed.has(source)).flatMap((source) => state?.pool.find((item) => item.path === source && item.status !== 'failed')?.id ?? []);
  await run(() => backend.setQueue([...(state?.queue ?? []), ...ids]));
}

/** Adds sources to the pool. While no output plays anything they are opened right away. */
function addSources(sources: string[] | null): void {
  if (sources === null || sources.length === 0 || state === null) return;
  if (state.slots.every((slot) => slot.path === null)) void openSources(sources);
  else void run(() => backend.addToPool(sources));
}

/** The file being sent from this browser; null while none is. */
let upload: { name: string; percent: number; abort: AbortController } | null = null;
/** Files that did not arrive, to be sent again. */
let unsent: File[] = [];
const uploadQueue: File[] = [];

const gigabytes = (bytes: number): number => bytes / 1e9;

function mayUpload(): boolean {
  return !backend.isDesktop && state?.allowUpload === true && controlling();
}

/** Sends files one after the other; more can be added meanwhile. */
async function uploadAll(files: Iterable<File>): Promise<void> {
  // Told before anything is sent: the app would only turn it away.
  const most = state?.maxUpload ?? Infinity;
  for (const file of files) {
    if (file.size <= most) uploadQueue.push(file);
    else reportError(new Error(t('uploadTooLarge', { name: file.name, size: gigabytes(most) })));
  }
  render();
  if (upload !== null) return;
  const before = new Set(state?.pool.map((item) => item.id));
  for (let file = uploadQueue.shift(); file !== undefined; file = uploadQueue.shift()) {
    const current = { name: file.name, percent: 0, abort: new AbortController() };
    const sending = file;
    upload = current;
    render();
    const sent = await run(
      () =>
        backend.uploadFile(
          sending,
          (percent) => {
            current.percent = percent;
            renderUpload();
          },
          current.abort.signal,
        ),
      true,
    );
    // The reason is on screen; the next file must not wipe it away.
    if (!sent) {
      const left = uploadQueue.splice(0);
      if (!current.abort.signal.aborted) unsent.push(sending, ...left);
    }
  }
  upload = null;
  render();
  // As with files at the computer: with nothing loaded yet they go onto the outputs at once.
  const arrived = state?.pool.filter((item) => item.uploaded && !before.has(item.id)) ?? [];
  if (state?.slots.every((slot) => slot.path === null)) void openSources(arrived.map((item) => item.path));
}
uploadFiles.addEventListener('change', () => {
  const files = [...(uploadFiles.files ?? [])];
  // So that the same file can be chosen again.
  uploadFiles.value = '';
  void uploadAll(files);
});
uploadCancel.addEventListener('click', () => upload?.abort.abort());
$('#upload-retry').addEventListener('click', () => {
  const files = unsent;
  unsent = [];
  void uploadAll(files);
});
$('#upload-discard').addEventListener('click', () => {
  unsent = [];
  render();
});

function renderUpload(): void {
  uploadFailed.hidden = unsent.length === 0 || upload !== null;
  if (unsent.length > 0) setText($('#upload-failed-text'), t(unsent.length === 1 ? 'uploadFailedOne' : 'uploadFailedMany', { name: unsent[0].name, count: unsent.length }));
  uploadBox.hidden = upload === null;
  if (upload === null) return;
  uploadBar.value = upload.percent;
  setText(uploadText, t('uploading', { name: upload.name, percent: upload.percent }));
}

const poolFilter = $('#pool-filter');
const poolSearch = $<HTMLInputElement>('#pool-search');
const poolFound = $('#pool-found');
poolSearch.addEventListener('input', () => {
  if (state !== null) renderPool(state);
});
poolSearch.addEventListener('keydown', (event) => {
  if (event.key !== 'Escape' || poolSearch.value === '') return;
  event.preventDefault();
  poolSearch.value = '';
  if (state !== null) renderPool(state);
});

function renderPool(current: PlayerState): void {
  poolEmpty.hidden = current.pool.length > 0;
  // A browser cannot look into the computer: its files are those of its own device.
  openFilesButton.hidden = !backend.isDesktop && !current.allowUpload;
  setText($('#ways-info'), t(backend.isDesktop ? 'waysDesktop' : 'waysBrowser'));
  setText($('#ways-limit'), backend.isDesktop || !current.allowUpload || current.maxUpload === null ? '' : t('uploadLimit', { size: gigabytes(current.maxUpload) }));
  renderUpload();
  // With a single entry there is nothing to search; what was typed then does not count.
  const searchable = current.pool.length > 1;
  const text = searchable ? poolSearch.value.trim() : '';
  const found = poolMatches(current.pool, text);
  poolFilter.hidden = !searchable;
  setText(poolFound, text === '' ? '' : t('poolFound', { found: found.length, all: current.pool.length }));
  pool.render(found, current.slots, getLanguage());
  infoDialog.update(current.pool);
  renderQueue(current);
}

if (backend.isDesktop) {
  backend.onFilesDropped((inside) => poolPanel.classList.toggle('drop', inside), addSources);
} else {
  const hasFiles = (event: DragEvent): boolean => event.dataTransfer?.types.includes('Files') === true;
  window.addEventListener('dragover', (event) => {
    if (!hasFiles(event)) return;
    // Otherwise the browser would open the file in place of this page.
    event.preventDefault();
    poolPanel.classList.toggle('drop', mayUpload());
  });
  window.addEventListener('dragleave', (event) => {
    if (event.relatedTarget === null) poolPanel.classList.remove('drop');
  });
  window.addEventListener('drop', (event) => {
    poolPanel.classList.remove('drop');
    if (!hasFiles(event)) return;
    event.preventDefault();
    if (mayUpload()) {
      void uploadAll(event.dataTransfer?.files ?? []);
    } else {
      actionError = t('uploadNotAllowed');
      render();
    }
  });
}

// ---- Timeline geometry ----

/** Scale the user chose, in pixels per second; null shows everything ("Alles", "All"). */
let zoomScale: number | null = null;
/** Time span of the lanes. Frozen while a clip is dragged, so the scale holds still. */
let range: TimeRange = visibleRange([]);
/** Pixels per second in use right now. */
let scale = 1;

function layout(): Layout {
  return { range, scale, pad: LANE_PAD_PX };
}
/** Width of the visible part of the lanes. */
let viewWidth = 0;
/** File of the main output the zoom belongs to; a new file shows everything again. */
let zoomedPath: string | null = null;
/** Scroll position this code set last; any other position means the user scrolled. */
let ownScrollLeft = 0;
let lastManualScroll = Number.NEGATIVE_INFINITY;
let tickSignature = '';

/** A clip that is being dragged to a new start position. */
interface ClipDrag {
  view: SlotView;
  pointerId: number;
  originX: number;
  originScroll: number;
  originMs: number;
  previewMs: number;
  limitMs: number;
  moved: boolean;
}

let clipDrag: ClipDrag | null = null;

/**
 * A seek chosen on the ruler. While the pointer is down `pointerId` is set;
 * after release the target stays until the backend answered, so the playhead
 * does not jump back for a moment.
 */
let scrub: { pointerId: number | null; seconds: number } | null = null;

function scrollTimelineTo(left: number): void {
  scroller.scrollLeft = left;
  // Read back: the browser clamps and rounds the value.
  ownScrollLeft = scroller.scrollLeft;
}

function totalDuration(current: PlayerState): number {
  return Number.isFinite(current.duration) && current.duration > 0 ? current.duration : 0;
}

/** Position to show: a pending seek, the slider being moved, or the playing position. */
function shownPosition(current: PlayerState): number {
  const duration = totalDuration(current);
  if (scrub) return scrub.seconds;
  if (positionInUse()) return positionInput.valueAsNumber;
  let position = Number.isFinite(current.position) ? current.position : 0;
  if (current.playing) position += current.speed * Math.min((performance.now() - stateAt) / 1000, MAX_EXTRAPOLATION_S);
  return Math.min(Math.max(position, 0), duration);
}

/** Start position to show for an output: dragged, just sent, or as reported. */
function shownStartMs(view: SlotView, slot: SlotState): number {
  if (clipDrag?.view === view) return clipDrag.previewMs;
  return view.pendingStartMs ?? slot.offsetMs;
}

function clipSpans(current: PlayerState): ClipSpan[] {
  const spans: ClipSpan[] = [{ start: 0, duration: totalDuration(current) }];
  current.slots.forEach((slot, index) => {
    const view = slotViews[index];
    if (slot.path === null || !view) return;
    spans.push({ start: msToSeconds(shownStartMs(view, slot)), duration: slot.duration ?? totalDuration(current) });
  });
  return spans;
}

function placePlayhead(current: PlayerState): void {
  const x = timeToX(shownPosition(current), layout());
  playhead.hidden = totalDuration(current) === 0;
  setStyle(playhead, 'transform', `translateX(${x.toFixed(2)}px)`);
  overviewPlayhead.hidden = playhead.hidden;
  setStyle(overviewPlayhead, 'left', `${((x / lanesWidth()) * 100).toFixed(3)}%`);
}

// ---- Overview strip of the zoom bar ----

/** Width of all lanes in pixels: what the overview strip stands for. */
function lanesWidth(): number {
  return Math.max(viewWidth, layoutWidth(layout()), 1);
}

/** Puts the window of the overview strip over the part of the lanes in view. */
function renderOverview(): void {
  const part = overviewWindow(scroller.scrollLeft, viewWidth, lanesWidth());
  setStyle(overviewFrame, 'left', `${(part.left * 100).toFixed(3)}%`);
  setStyle(overviewFrame, 'width', `${(part.width * 100).toFixed(3)}%`);
  overview.classList.toggle('whole', part.width >= 1);
}

/** Dragging on the overview strip: where in the window the pointer holds it, as a fraction of the strip. */
let overviewDrag: { pointerId: number; grip: number } | null = null;

function overviewFraction(clientX: number): number {
  const box = overview.getBoundingClientRect();
  return box.width > 0 ? (clientX - box.left) / box.width : 0;
}

function dragOverview(clientX: number): void {
  if (overviewDrag === null) return;
  scroller.scrollLeft = overviewScroll(overviewFraction(clientX) - overviewDrag.grip, viewWidth, lanesWidth());
  renderOverview();
}

overview.addEventListener('pointerdown', (event) => {
  if (event.button !== 0 || zoomScale === null || overviewDrag !== null) return;
  event.preventDefault();
  const part = overviewWindow(scroller.scrollLeft, viewWidth, lanesWidth());
  const at = overviewFraction(event.clientX);
  // A press beside the window brings its middle there first.
  const inside = at >= part.left && at <= part.left + part.width;
  overviewDrag = { pointerId: event.pointerId, grip: inside ? at - part.left : part.width / 2 };
  overview.setPointerCapture(event.pointerId);
  overview.classList.add('dragging');
  dragOverview(event.clientX);
});
overview.addEventListener('pointermove', (event) => {
  if (overviewDrag?.pointerId === event.pointerId) dragOverview(event.clientX);
});
for (const type of ['pointerup', 'pointercancel'] as const) {
  overview.addEventListener(type, (event) => {
    if (overviewDrag?.pointerId !== event.pointerId) return;
    overviewDrag = null;
    overview.classList.remove('dragging');
  });
}

function renderTicks(): void {
  const spacing = tickSpacing(scale);
  const from = scroller.scrollLeft - TICK_OVERSCAN_PX;
  const to = scroller.scrollLeft + viewWidth + TICK_OVERSCAN_PX;
  const ticks = ticksBetween(layout(), from, to, spacing);
  const width = Math.max(viewWidth, layoutWidth(layout()));
  const signature = [scale, range.start, width, spacing.minor, ticks[0]?.time, ticks[ticks.length - 1]?.time].join('|');
  if (signature === tickSignature) return;
  tickSignature = signature;

  const marks: HTMLElement[] = [];
  const lines: HTMLElement[] = [];
  for (const tick of ticks) {
    const mark = document.createElement('span');
    mark.className = tick.major ? 'tick major' : 'tick';
    mark.style.left = `${tick.x.toFixed(2)}px`;
    if (tick.major) {
      const text = formatTick(tick.time, spacing.major);
      // A label that would be cut off at the right end is left out.
      if (tick.x + TICK_LABEL_GAP_PX + text.length * TICK_CHAR_PX <= width) {
        const label = document.createElement('span');
        label.className = 'tick-label';
        label.textContent = text;
        mark.append(label);
      }
      const line = document.createElement('span');
      line.className = tick.time === 0 ? 'gridline zero' : 'gridline';
      line.style.left = mark.style.left;
      lines.push(line);
    }
    marks.push(mark);
  }
  ruler.replaceChildren(...marks);
  gridlines.replaceChildren(...lines);
}

/** Sizes the lanes, places clips, ticks and playhead. Cheap when nothing changed. */
function renderTimeline(current: PlayerState): void {
  // The ruler sits in the lanes column: beside the headers on a wide window,
  // at the left edge on a narrow one.
  const lanesLeft = ruler.offsetLeft;
  viewWidth = Math.max(0, scroller.clientWidth - lanesLeft);

  const masterPath = mainSlot(current)?.path ?? null;
  if (masterPath !== zoomedPath) {
    zoomedPath = masterPath;
    zoomScale = null;
  }

  if (!clipDrag) {
    const next = visibleRange(clipSpans(current));
    if (next.start !== range.start || next.end !== range.end) {
      // Keep the same moment at the left edge when the range grows to the left.
      const shift = (range.start - next.start) * scale;
      range = next;
      if (zoomScale !== null && shift !== 0) scrollTimelineTo(scroller.scrollLeft + shift);
    }
  }

  const fit = fitScale(range, viewWidth, LANE_PAD_PX);
  scale = zoomScale === null ? fit : clampScale(zoomScale, fit);
  const width = zoomScale === null ? viewWidth : Math.max(viewWidth, Math.round(layoutWidth(layout())));
  setStyle(grid, '--tl-w', `${width}px`);
  setStyle(grid, '--view-w', `${viewWidth}px`);
  setStyle(grid, '--scroll-w', `${scroller.clientWidth}px`);

  const limitMs = startLimitMs([totalDuration(current), ...current.slots.map((slot) => slot.duration)]);
  current.slots.forEach((slot, index) => {
    const view = slotViews[index];
    if (view) renderClip(view, slot, current, limitMs);
  });

  renderTicks();
  placePlayhead(current);
  renderOverview();

  zoomOutButton.disabled = zoomScale === null;
  zoomInButton.disabled = scale >= MAX_SCALE || fit >= MAX_SCALE;
  zoomFitButton.disabled = false;
  setAttr(zoomFitButton, 'aria-pressed', String(zoomScale === null));
}

/** Zooms by a factor around a point of the visible lanes (default: playhead or centre). */
function zoomBy(factor: number, anchorX?: number): void {
  if (!state || viewWidth <= 0 || shownView !== 'playback') return;
  const fit = fitScale(range, viewWidth, LANE_PAD_PX);
  let anchor = anchorX;
  if (anchor === undefined) {
    const playheadX = timeToX(shownPosition(state), layout()) - scroller.scrollLeft;
    anchor = playheadX >= 0 && playheadX <= viewWidth ? playheadX : viewWidth / 2;
  }
  const next = zoomAt(layout(), factor, anchor, scroller.scrollLeft, fit);
  zoomScale = next.scale <= fit * 1.0001 ? null : next.scale;
  renderTimeline(state);
  scrollTimelineTo(zoomScale === null ? 0 : next.scrollLeft);
  renderTicks();
  renderOverview();
}

zoomInButton.addEventListener('click', () => zoomBy(2));
zoomOutButton.addEventListener('click', () => zoomBy(0.5));
zoomFitButton.addEventListener('click', () => zoomBy(0));

scroller.addEventListener(
  'wheel',
  (event) => {
    if (!event.ctrlKey) return;
    // Otherwise the browser zooms the whole page.
    event.preventDefault();
    const laneViewLeft = scroller.getBoundingClientRect().left + ruler.offsetLeft;
    zoomBy(Math.exp(-event.deltaY * 0.0015), Math.min(Math.max(event.clientX - laneViewLeft, 0), viewWidth));
  },
  { passive: false },
);

let ticksQueued = false;
scroller.addEventListener('scroll', () => {
  if (shownView !== 'playback') return;
  if (Math.abs(scroller.scrollLeft - ownScrollLeft) > 1) lastManualScroll = performance.now();
  ownScrollLeft = scroller.scrollLeft;
  if (ticksQueued) return;
  ticksQueued = true;
  requestAnimationFrame(() => {
    ticksQueued = false;
    renderTicks();
    renderOverview();
    for (const view of slotViews) drawWave(view);
  });
});

new ResizeObserver(() => render()).observe(scroller);

/** Moves the playhead between polls and keeps it in view while playing zoomed in. */
function animate(): void {
  if (state?.playing && shownView === 'playback') {
    placePlayhead(state);
    const idle = !clipDrag && !scrub && performance.now() - lastManualScroll > MANUAL_SCROLL_PAUSE_MS;
    if (zoomScale !== null && idle) {
      const target = followScroll(timeToX(shownPosition(state), layout()), scroller.scrollLeft, viewWidth);
      if (target !== scroller.scrollLeft) scrollTimelineTo(target);
    }
  }
  requestAnimationFrame(animate);
}

// ---- Seeking on the ruler ----

function rulerTime(clientX: number, current: PlayerState): number {
  const time = xToTime(clientX - ruler.getBoundingClientRect().left, layout());
  return Math.min(Math.max(time, 0), totalDuration(current));
}

function previewScrub(current: PlayerState): void {
  placePlayhead(current);
  setText(timeText, timeReadout(shownPosition(current), totalDuration(current), current.live));
}

ruler.addEventListener('pointerdown', (event) => {
  if (event.button !== 0 || !state || mainSlot(state)?.path == null || scrub?.pointerId != null) return;
  capturePointer(ruler, event.pointerId);
  scrub = { pointerId: event.pointerId, seconds: rulerTime(event.clientX, state) };
  ruler.classList.add('scrubbing');
  previewScrub(state);
});

ruler.addEventListener('pointermove', (event) => {
  if (!state || !scrub || scrub.pointerId !== event.pointerId) return;
  scrub.seconds = rulerTime(event.clientX, state);
  previewScrub(state);
});

function endScrub(commit: boolean): void {
  if (!scrub || scrub.pointerId === null) return;
  releasePointer(ruler, scrub.pointerId);
  ruler.classList.remove('scrubbing');
  if (!commit) {
    scrub = null;
    render();
    return;
  }
  // One seek, on release. The target stays shown until the answer is here.
  const pending = { pointerId: null, seconds: scrub.seconds };
  scrub = pending;
  void run(() => backend.seek(pending.seconds)).then(() => {
    if (scrub === pending) {
      scrub = null;
      render();
    }
  });
}

ruler.addEventListener('pointerup', (event) => {
  if (scrub?.pointerId === event.pointerId) endScrub(true);
});
ruler.addEventListener('pointercancel', (event) => {
  if (scrub?.pointerId === event.pointerId) endScrub(false);
});

// ---- Outputs ----

/**
 * One row of the timeline: the header with the controls and the lane with the
 * clip. A view belongs to a position, not to a particular output: when an
 * output is removed the later ones move up and the last row disappears.
 */
interface SlotView {
  index: SlotIndex;
  header: HTMLElement;
  lane: HTMLElement;
  trackSelect: HTMLSelectElement;
  deviceSelect: HTMLSelectElement;
  testButton: HTMLButtonElement;
  testStatus: HTMLElement;
  /** Timer that takes the green light off the test tone button again. */
  testTimer: number | undefined;
  refreshDevicesButton: HTMLButtonElement;
  poolSelect: HTMLSelectElement;
  nameInput: HTMLInputElement;
  /** Hidden while the output has no source. */
  clearFileButton: HTMLButtonElement;
  /** Hidden on the main output. */
  removeSlotButton: HTMLButtonElement;
  moveSlotButton: HTMLButtonElement;
  /** The tick: pressed on the main output, makes any other the main one. */
  mainButton: HTMLButtonElement;
  startRow: HTMLElement;
  volume: HTMLInputElement;
  volumeOut: HTMLOutputElement;
  muteButton: HTMLButtonElement;
  volumeInUse: () => boolean;
  /** Hidden on the main output: it sets the clock, the others are placed against it. */
  startInput: HTMLInputElement;
  driftText: HTMLElement;
  /** How many browsers are linked to the output; hidden while there are none. */
  linkedTag: HTMLElement;
  remoteOnlyButton: HTMLButtonElement;
  /** Only the delayed start is in there, which the main output has none of. */
  more: HTMLElement;
  clip: HTMLElement;
  clipLock: SVGElement;
  /** The waveform behind the clip's label. */
  wave: HTMLCanvasElement;
  /** What the waveform belongs to: track and path; null if there is none to have. */
  waveKey: string | null;
  wavePeaks: Uint8Array | null;
  waveBucketMs: number;
  /** Nothing more to ask: the waveform is there, or there is none. */
  waveSettled: boolean;
  waveAsking: boolean;
  waveAskedAt: number;
  /** What the canvas shows now; drawn again only when this changes. */
  waveSignature: string;
  /** The clip on its lane as last laid out, in pixels. */
  clipLeft: number;
  clipWidth: number;
  clipName: HTMLElement;
  clipMeta: HTMLElement;
  clipStream: SVGElement;
  laneEmpty: HTMLElement;
  /** Start position that was sent and not confirmed yet; shown instead of the reported one. */
  pendingStartMs: number | null;
  startsInFlight: number;
  testing: boolean;
}

const slotViews: SlotView[] = [];

/** How long the test tone button stays green after a tone that played. */
const TEST_OK_MS = 4000;

function clearTestStatus(view: SlotView): void {
  window.clearTimeout(view.testTimer);
  view.testButton.classList.remove('ok', 'failed');
  view.testButton.title = t('testTone');
  view.testStatus.textContent = '';
}

/** Lights the test tone button: green for a while if the tone played, red until the next try if not. */
function showTestResult(view: SlotView, error: string | null): void {
  view.testButton.classList.add(error === null ? 'ok' : 'failed');
  const text = error ?? t('deviceWorks');
  view.testButton.title = t('testResult', { result: text });
  // Read out by screen readers; not shown, so nothing moves.
  view.testStatus.textContent = text;
  if (error === null) view.testTimer = window.setTimeout(() => clearTestStatus(view), TEST_OK_MS);
}

async function playTestTone(view: SlotView): Promise<void> {
  const device = view.deviceSelect.value;
  view.testing = true;
  clearTestStatus(view);
  render();
  try {
    await backend.testDevice(device, view.index);
    showTestResult(view, null);
  } catch (error) {
    showTestResult(view, errorMessage(error));
  } finally {
    view.testing = false;
    render();
  }
}

async function changeSlots(command: () => Promise<PlayerState>, slow = false): Promise<boolean> {
  if (sourcesBusy()) return false;
  changingSlots = true;
  render();
  try {
    return await run(command, slow);
  } finally {
    changingSlots = false;
    render();
  }
}

// ---- Moving an output to another place ----

/** The output being dragged by its handle, and the row it is over. */
let slotDrag: { from: SlotIndex; target: SlotIndex; pointerId: number } | null = null;

/** The row at this height of the window. */
function rowAt(y: number): SlotIndex {
  let row = 0;
  for (const view of slotViews) {
    if (view.header.getBoundingClientRect().top <= y) row = view.index;
  }
  return row;
}

/** Fades the dragged output and draws the line where it would go. */
function markSlotDrag(): void {
  for (const view of slotViews) {
    const dragged = slotDrag !== null && view.index === slotDrag.from;
    const target = slotDrag !== null && !dragged && view.index === slotDrag.target;
    const above = target && slotDrag !== null && slotDrag.target < slotDrag.from;
    for (const cell of [view.header, view.lane]) {
      cell.classList.toggle('dragging', dragged);
      cell.classList.toggle('drop-above', above);
      cell.classList.toggle('drop-below', target && !above);
    }
  }
}

function endSlotDrag(commit: boolean): void {
  if (slotDrag === null) return;
  const { from, target } = slotDrag;
  slotDrag = null;
  markSlotDrag();
  if (commit) moveOutput(from, target);
}

/** Puts an output at another place. */
function moveOutput(from: SlotIndex, to: SlotIndex): void {
  if (from === to || to < 0 || to >= slotViews.length) return;
  void changeSlots(() => backend.moveSlot(from, to)).then((moved) => {
    if (!moved) return;
    // Other outputs sit in these rows now, so the test results shown there are theirs no more.
    for (const view of slotViews.slice(Math.min(from, to), Math.max(from, to) + 1)) clearTestStatus(view);
    slotViews[to]?.moveSlotButton.focus();
  });
}

function startLimitNow(current: PlayerState): number {
  return startLimitMs([totalDuration(current), ...current.slots.map((slot) => slot.duration)]);
}

/**
 * Sends a new start position. Until the backend confirmed the last one sent,
 * the view shows the sent value, so quick steps add up instead of each
 * starting from a stale state.
 */
function sendStart(view: SlotView, startMs: number): void {
  if (!state) return;
  const target = clampStartMs(startMs, startLimitNow(state));
  view.pendingStartMs = target;
  view.startsInFlight++;
  render();
  void run(() => backend.setOffset(view.index, target)).then(() => {
    view.startsInFlight--;
    if (view.startsInFlight === 0) {
      view.pendingStartMs = null;
      render(true);
    }
  });
}

function nudgeStart(view: SlotView, deltaMs: number): void {
  const slot = state?.slots[view.index];
  if (slot) sendStart(view, (view.pendingStartMs ?? slot.offsetMs) + deltaMs);
}

function endClipDrag(commit: boolean): void {
  const drag = clipDrag;
  if (!drag) return;
  clipDrag = null;
  releasePointer(drag.view.clip, drag.pointerId);
  drag.view.clip.classList.remove('dragging');
  // One command, on release, and only if the clip really ended up elsewhere.
  if (commit && drag.moved && drag.previewMs !== drag.originMs) sendStart(drag.view, drag.previewMs);
  else render();
}

function wireClipDrag(view: SlotView): void {
  const clip = view.clip;

  clip.addEventListener('pointerdown', (event) => {
    const slot = state?.slots[view.index];
    if (event.button !== 0 || !state || !slot || slot.path === null || clipDrag) return;
    // The main output sets the clock: its clip stays put.
    if (state.master === view.index) return;
    capturePointer(clip, event.pointerId);
    const originMs = view.pendingStartMs ?? slot.offsetMs;
    clipDrag = {
      view,
      pointerId: event.pointerId,
      originX: event.clientX,
      originScroll: scroller.scrollLeft,
      originMs,
      previewMs: originMs,
      limitMs: startLimitNow(state),
      moved: false,
    };
  });

  clip.addEventListener('pointermove', (event) => {
    const drag = clipDrag;
    if (!state || !drag || drag.view !== view || drag.pointerId !== event.pointerId) return;
    // Scrolling during the drag moves the lane under the pointer, too.
    const deltaPx = event.clientX - drag.originX + (scroller.scrollLeft - drag.originScroll);
    if (!drag.moved && Math.abs(deltaPx) < DRAG_THRESHOLD_PX) return;
    drag.moved = true;
    clip.classList.add('dragging');
    drag.previewMs = draggedStartMs(drag.originMs, deltaPx, scale, drag.limitMs);
    render();
  });

  clip.addEventListener('pointerup', (event) => {
    if (clipDrag?.view === view && clipDrag.pointerId === event.pointerId) endClipDrag(true);
  });
  // A touch that turned into page scrolling ends here.
  clip.addEventListener('pointercancel', (event) => {
    if (clipDrag?.view === view && clipDrag.pointerId === event.pointerId) endClipDrag(false);
  });

  clip.addEventListener('keydown', (event) => {
    if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
    if (event.ctrlKey || event.metaKey || event.altKey || clipDrag || state?.master === view.index) return;
    event.preventDefault();
    const step = NUDGE_MS * (event.shiftKey ? 10 : 1);
    nudgeStart(view, event.key === 'ArrowLeft' ? -step : step);
  });
}

function buildSlot(index: SlotIndex): SlotView {
  const fragment = slotTemplate.content.cloneNode(true) as DocumentFragment;
  const header = $('.th', fragment);
  const lane = $('.lane', fragment);
  const number = index + 1;
  const id = (part: string): string => `slot${index}-${part}`;

  // Row 1 of the grid is the ruler.
  for (const cell of [header, lane]) {
    cell.style.setProperty('--row', String(index + 2));
    cell.classList.add(`n${number}`);
  }

  $('.badge', header).textContent = String(number);
  const nameInput = $<HTMLInputElement>('.slot-name', header);
  nameInput.id = id('name');
  nameInput.value = numberLabel(index);

  const bind = (labelSelector: string, control: HTMLElement, part: string): void => {
    control.id = id(part);
    $<HTMLLabelElement>(labelSelector, header).htmlFor = control.id;
  };
  const trackSelect = $<HTMLSelectElement>('.track-select', header);
  const deviceSelect = $<HTMLSelectElement>('.device-select', header);
  const volume = $<HTMLInputElement>('.volume', header);
  const testButton = $<HTMLButtonElement>('.test', header);
  const muteButton = $<HTMLButtonElement>('.mute', header);
  const clip = $('.clip', lane);
  trackSelect.id = id('track');
  deviceSelect.id = id('device');
  clip.id = id('clip');
  volume.id = id('volume');
  const volumeOut = $<HTMLOutputElement>('.volume-out', header);
  volumeOut.htmlFor.add(volume.id);

  const startInput = $<HTMLInputElement>('.start-input', header);
  bind('.start-label', startInput, 'start');
  const moveSlotButton = $<HTMLButtonElement>('.move-slot', header);
  const removeSlotButton = $<HTMLButtonElement>('.remove-slot', header);
  const mainButton = $<HTMLButtonElement>('.main-slot', header);
  const clearFileButton = $<HTMLButtonElement>('.clear-file', header);

  const view: SlotView = {
    index,
    header,
    lane,
    trackSelect,
    deviceSelect,
    testButton,
    testStatus: $('.test-status', header),
    testTimer: undefined,
    refreshDevicesButton: $<HTMLButtonElement>('.refresh-devices', header),
    poolSelect: $<HTMLSelectElement>('.pool-select', header),
    nameInput,
    clearFileButton,
    removeSlotButton,
    moveSlotButton,
    mainButton,
    startRow: $('.th-start', header),
    volume,
    volumeOut,
    muteButton,
    volumeInUse: trackSliderUse(volume),
    startInput,
    driftText: $('.drift', header),
    linkedTag: $('.linked', header),
    remoteOnlyButton: $<HTMLButtonElement>('.remote-only', header),
    more: $('.more', header),
    clip,
    clipLock: $<SVGElement>('.clip-lock', clip),
    wave: $<HTMLCanvasElement>('.clip-wave', clip),
    waveKey: null,
    wavePeaks: null,
    waveBucketMs: 0,
    waveSettled: true,
    waveAsking: false,
    waveAskedAt: 0,
    waveSignature: '',
    clipLeft: 0,
    clipWidth: 0,
    clipName: $('.clip-name', clip),
    clipMeta: $('.clip-meta', clip),
    clipStream: $<SVGElement>('.clip-stream', clip),
    laneEmpty: $('.lane-empty', lane),
    pendingStartMs: null,
    startsInFlight: 0,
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
  view.remoteOnlyButton.addEventListener('click', () => {
    clearTestStatus(view);
    const remoteOnly = view.remoteOnlyButton.getAttribute('aria-pressed') !== 'true';
    void run(() => backend.setRemoteOnly(index, remoteOnly));
  });
  view.refreshDevicesButton.addEventListener('click', () => void refreshDevices());
  view.poolSelect.addEventListener('change', () => {
    const pick = parseChoice(view.poolSelect.value);
    if (pick !== null) void assignPick(pick, index);
  });
  clearFileButton.addEventListener('click', () => void run(() => backend.clearSlot(index)));

  // The name: typed into its box, sent when the box is left or Enter is pressed.
  nameInput.addEventListener('focus', () => nameInput.select());
  nameInput.addEventListener('change', () => {
    const typed = nameInput.value.trim();
    // The number is what an output without a name shows; it is not a name.
    void run(() => backend.setSlotName(index, typed === numberLabel(index) ? '' : typed));
  });
  nameInput.addEventListener('blur', () => render());
  nameInput.addEventListener('keydown', (event) => {
    if (event.key === 'Enter') {
      nameInput.blur();
    } else if (event.key === 'Escape') {
      nameInput.value = outputLabel(index);
      nameInput.blur();
    }
  });

  mainButton.addEventListener('click', () => {
    if (state?.master !== index) void changeSlots(() => backend.setMaster(index), true);
  });

  {
    const handle = moveSlotButton;
    handle.addEventListener('pointerdown', (event) => {
      if (event.button !== 0 || handle.disabled || slotDrag !== null) return;
      event.preventDefault();
      handle.focus();
      handle.setPointerCapture(event.pointerId);
      slotDrag = { from: index, target: index, pointerId: event.pointerId };
      markSlotDrag();
    });
    handle.addEventListener('pointermove', (event) => {
      if (slotDrag?.pointerId !== event.pointerId) return;
      const target = rowAt(event.clientY);
      if (target !== slotDrag.target) {
        slotDrag.target = target;
        markSlotDrag();
      }
    });
    handle.addEventListener('pointerup', (event) => {
      if (slotDrag?.pointerId === event.pointerId) endSlotDrag(true);
    });
    handle.addEventListener('pointercancel', () => endSlotDrag(false));
    handle.addEventListener('keydown', (event) => {
      if (event.key === 'Escape' && slotDrag !== null) {
        endSlotDrag(false);
      } else if (event.key === 'ArrowUp' || event.key === 'ArrowDown') {
        event.preventDefault();
        moveOutput(index, index + (event.key === 'ArrowUp' ? -1 : 1));
      }
    });
  }

  removeSlotButton.addEventListener('click', () => {
    void changeSlots(() => backend.removeSlot(index)).then((removed) => {
      // The outputs behind the removed one moved up into these rows, so the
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

  {
    const input = startInput;
    input.addEventListener('change', () => {
      if (Number.isFinite(input.valueAsNumber)) sendStart(view, secondsToMs(input.valueAsNumber));
      else render(true);
    });
    for (const button of header.querySelectorAll<HTMLButtonElement>('[data-nudge]')) {
      button.addEventListener('click', () => nudgeStart(view, Number(button.dataset.nudge)));
    }
    $('.start-reset', header).addEventListener('click', () => sendStart(view, 0));
    wireClipDrag(view);
  }

  // Before the overlays (grid lines, playhead), which stay last.
  gridlines.before(fragment);
  return view;
}

/**
 * Creates or drops rows at the end until there is one per output. Existing
 * rows are never rebuilt, so an opened "Mehr" stays open.
 */
function syncSlotViews(count: number): void {
  while (slotViews.length < count) slotViews.push(buildSlot(slotViews.length));
  while (slotViews.length > count) {
    const view = slotViews.pop();
    if (clipDrag?.view === view) endClipDrag(false);
    view?.header.remove();
    view?.lane.remove();
  }
}

// ---- Rendering ----

/** Says that the app cannot be reached, and for how long. */
function renderConnection(): void {
  const since = connectionLost ? lastContact : null;
  showConnection(connectionBadge, since);
  // Beside the popup it would be said twice; in full screen the page is not to be seen.
  showConnection(pictureConnection, saidInPicture() && document.fullscreenElement !== null ? since : null);
}
document.addEventListener('fullscreenchange', renderConnection);
// Of its own, because a poll without an answer can take a while.
window.setInterval(renderConnection, 1000);

/** Whether this window or browser offers to open copy-protected pages, kept for next time. */
const PROTECTED_PAGES_KEY = 'audiosyncroute.protectedPages';
const protectedPagesInput = $<HTMLInputElement>('#protected-pages');
try {
  protectedPagesInput.checked = localStorage.getItem(PROTECTED_PAGES_KEY) === 'true';
} catch {
  // Storage can be switched off; then it is off at every start.
}
const applyProtectedPages = (): boolean => document.documentElement.classList.toggle('protected-pages', protectedPagesInput.checked);
applyProtectedPages();
protectedPagesInput.addEventListener('change', () => {
  applyProtectedPages();
  try {
    localStorage.setItem(PROTECTED_PAGES_KEY, String(protectedPagesInput.checked));
  } catch {
    // Not being able to remember the choice is no reason to fail.
  }
});

function openProtected(address: string): void {
  void backend.openProtected(address).catch((error) => {
    reportError(error);
    render();
  });
}

let bannerSignature = '';
/** Messages the user has closed; one comes back only after it was gone meanwhile. */
let closedMessages = new Set<string>();
$('#banner-close').addEventListener('click', () => {
  for (const message of bannerSignature.split('\n')) closedMessages.add(message);
  renderBanner();
});

function renderBanner(): void {
  renderConnection();
  const candidates = [
    tools !== null && tools.mpv.version === null ? t('mpvMissingBanner') : null,
    actionError,
    sourceNotice,
    state?.notice ?? null,
  ];
  const current = [...new Set(candidates.filter((message): message is string => !!message).map((message) => message.replace(/\n/g, ' ')))];
  closedMessages = new Set(current.filter((message) => closedMessages.has(message)));
  // What an entry of the pool says already is not said twice.
  const told = (state?.pool ?? []).flatMap((item) => (item.error === null ? [] : [item.error.replace(/\n/g, ' ')]));
  const messages = current.filter((message) => !closedMessages.has(message) && !told.some((error) => message.includes(error)));
  const signature = messages.join('\n');
  // Rewriting an unchanged alert would make screen readers announce it again.
  if (signature === bannerSignature) return;
  bannerSignature = signature;
  $('#banner-text').replaceChildren(
    ...messages.map((message) => messageLine('p', '', message, openProtected)),
  );
  banner.hidden = messages.length === 0;
}

/** Name of what an output plays. The backend names files and streams alike. */
function sourceLabel(slot: SlotState | undefined): string {
  if (!slot || slot.path === null) return t('noSource');
  return slot.fileName ?? t('unnamedSource');
}

function renderSlot(view: SlotView, slot: SlotState, current: PlayerState, force: boolean): void {
  if (slot.tracks.length === 0) {
    const label = slot.path === null ? t('noSource') : t('noTrack');
    syncSelect(view.trackSelect, [{ value: '', label }], '', true);
    view.trackSelect.disabled = true;
  } else {
    const options = slot.tracks.map((track, index) => ({ value: String(track.id), label: trackLabel(track, index) }));
    syncSelect(view.trackSelect, options, slot.track === null ? '' : String(slot.track), force);
    view.trackSelect.disabled = false;
  }

  const inUse = current.slots.map((other) => other.device);
  if (slot.remoteOnly) syncSelect(view.deviceSelect, [{ value: slot.device, label: t('remoteOnly') }], slot.device, true);
  else {
    const taken = current.slots.filter((other) => other !== slot && !other.remoteOnly).map((other) => other.device);
    syncSelect(view.deviceSelect, deviceOptions(devices, inUse, slot.device, taken), slot.device, force);
  }
  view.deviceSelect.disabled = slot.remoteOnly;
  // A browser that shows this page is the remote control; the window asks whether it is on.
  const remoteOn = !backend.isDesktop || remote?.enabled === true;
  view.remoteOnlyButton.hidden = !remoteOn && !slot.remoteOnly;
  setAttr(view.remoteOnlyButton, 'aria-pressed', String(slot.remoteOnly));
  view.remoteOnlyButton.disabled = sourcesBusy();
  view.linkedTag.hidden = slot.linked === 0;
  setText(view.linkedTag, t('linked', { count: slot.linked }));
  // Without a device there is nothing to test.
  view.testButton.disabled = view.testing || slot.remoteOnly || slot.device === NO_DEVICE;
  view.refreshDevicesButton.disabled = refreshingDevices;

  const busy = sourcesBusy();
  const choice = currentChoice(current.pool, slot);
  const choices = poolChoices(current.pool, trackLabel);
  view.poolSelect.hidden = choices.length === 0;
  syncSelect(view.poolSelect, choice === '' ? [{ value: '', label: t('poolChoose') }, ...choices] : choices, choice, force);
  view.poolSelect.disabled = busy;
  syncWaveform(view, slot);

  const main = current.master === view.index;
  const label = slot.name ?? numberLabel(view.index);
  setAttr(view.header, 'aria-label', label);
  // Not while the user is typing a new name into the box.
  if (document.activeElement !== view.nameInput && view.nameInput.value !== label) view.nameInput.value = label;
  view.nameInput.disabled = false;

  view.clearFileButton.hidden = slot.path === null;
  view.clearFileButton.disabled = busy;
  // The backend keeps the main output.
  view.removeSlotButton.hidden = main;
  view.removeSlotButton.disabled = busy;
  view.moveSlotButton.hidden = false;
  view.moveSlotButton.disabled = busy;
  setAttr(view.mainButton, 'aria-pressed', String(main));
  setAttr(view.mainButton, 'title', main ? t('clockHint') : t('makeMain'));
  view.mainButton.disabled = busy;
  view.startRow.hidden = main;
  view.more.hidden = main;
  view.driftText.hidden = main;

  const volume = Math.round(slot.volume);
  if (!view.volumeInUse() && view.volume.valueAsNumber !== volume) view.volume.value = String(volume);
  setText(view.volumeOut, `${view.volumeInUse() ? view.volume.valueAsNumber : volume} %`);
  view.volume.disabled = false;
  setAttr(view.muteButton, 'aria-pressed', String(slot.muted));
  view.muteButton.disabled = false;

  if (force || document.activeElement !== view.startInput) {
    const value = startInputValue(shownStartMs(view, slot));
    if (view.startInput.value !== value) view.startInput.value = value;
  }
  // As in the graph: plus is later than it should be.
  setText(view.driftText, t('drift', { value: slot.driftMs === null ? '–' : formatMs(-slot.driftMs) }));
}

// ---- Waveforms in the clips ----

/** How often a waveform that is still being worked out is asked for again. */
const WAVE_POLL_MS = 1000;
/** Drawn beyond both edges of the view, so that scrolling a little needs no new drawing. */
const WAVE_MARGIN_PX = 300;
/** The view counts as moved only in steps of this; see `WAVE_MARGIN_PX`. */
const WAVE_STEP_PX = 150;

/**
 * Files and fetched videos have a waveform per audio track; other streams and empty outputs have none,
 * and nothing has one while waveforms are switched off in the settings.
 */
function waveKeyOf(slot: SlotState): string | null {
  if (state?.showWaveform !== true) return null;
  return slot.path !== null && (!slot.isStream || slot.fetched) && slot.track !== null ? `${slot.track}\n${slot.path}` : null;
}

/** Asks for the waveform of what the output plays now, until it is there. */
function syncWaveform(view: SlotView, slot: SlotState): void {
  const key = waveKeyOf(slot);
  if (key !== view.waveKey) {
    view.waveKey = key;
    view.wavePeaks = null;
    view.waveSettled = key === null;
    view.waveAskedAt = 0;
  }
  if (view.waveSettled || view.waveAsking || performance.now() - view.waveAskedAt < WAVE_POLL_MS) return;
  view.waveAsking = true;
  view.waveAskedAt = performance.now();
  void backend
    .getWaveform(view.index)
    .then((wave) => {
      // The output may play something else by now.
      if (view.waveKey !== key) return;
      if (wave.status === 'ready') {
        view.wavePeaks = decodePeaks(wave.peaks);
        view.waveBucketMs = wave.bucketMs;
        view.waveSettled = true;
        drawWave(view);
      } else if (wave.status === 'none') {
        view.waveSettled = true;
      }
    })
    .catch(() => {
      // Asked again with the next poll.
    })
    .finally(() => {
      view.waveAsking = false;
    });
}

/**
 * Draws the part of the waveform that is in view. A whole clip can be far
 * wider than a canvas may be, so the canvas covers only that part and moves
 * along inside the clip.
 */
function drawWave(view: SlotView): void {
  const canvas = view.wave;
  const viewLeft = Math.floor(scroller.scrollLeft / WAVE_STEP_PX) * WAVE_STEP_PX;
  const part =
    view.wavePeaks === null || view.clip.hidden
      ? null
      : visiblePart(view.clipLeft, view.clipWidth, viewLeft, viewWidth + WAVE_STEP_PX, WAVE_MARGIN_PX);
  if (part === null || view.wavePeaks === null) {
    if (!canvas.hidden) canvas.hidden = true;
    view.waveSignature = '';
    return;
  }
  const height = view.clip.clientHeight;
  const ratio = window.devicePixelRatio || 1;
  const signature = [view.waveKey, scale, part.left, part.width, height, ratio].join('|');
  if (signature === view.waveSignature) return;
  view.waveSignature = signature;

  canvas.hidden = false;
  canvas.style.left = `${part.left}px`;
  canvas.style.width = `${part.width}px`;
  // Setting the size also clears the canvas.
  canvas.width = Math.max(1, Math.round(part.width * ratio));
  canvas.height = Math.max(1, Math.round(height * ratio));
  const context = canvas.getContext('2d');
  if (!context) return;
  const heights = columnHeights(view.wavePeaks, view.waveBucketMs, part.left / scale, scale * ratio, canvas.width);
  context.fillStyle = getComputedStyle(view.clip).color;
  const middle = canvas.height / 2;
  for (let column = 0; column < heights.length; column++) {
    if (heights[column] === 0) continue;
    // Even the quietest sound gets a line one can see.
    const half = Math.max(heights[column] * middle * 0.92, ratio / 2);
    context.fillRect(column, middle - half, 1, half * 2);
  }
}

/** The clip of one output: where it sits on the lane and what it says. */
function renderClip(view: SlotView, slot: SlotState, current: PlayerState, limitMs: number): void {
  const loaded = slot.path !== null;
  view.clip.hidden = !loaded;
  view.laneEmpty.hidden = loaded;
  if (!loaded) {
    drawWave(view);
    return;
  }

  const startMs = shownStartMs(view, slot);
  const box = clipBox({ start: msToSeconds(startMs), duration: slot.duration ?? totalDuration(current) }, layout());
  setStyle(view.clip, 'left', `${box.left.toFixed(2)}px`);
  // Never thinner than a handle one can still grab.
  setStyle(view.clip, 'width', `${Math.max(box.width, 6).toFixed(2)}px`);
  view.clipLeft = box.left;
  view.clipWidth = box.width;
  drawWave(view);

  setText(view.clipName, sourceLabel(slot));
  view.clipStream.toggleAttribute('hidden', !slot.isStream);
  const trackIndex = slot.tracks.findIndex((track) => track.id === slot.track);
  const parts = [trackIndex >= 0 ? trackLabel(slot.tracks[trackIndex], trackIndex) : null];
  const main = current.master === view.index;
  if (!main && startMs !== 0) parts.push(t('startAt', { value: formatStart(startMs) }));
  setText(view.clipMeta, parts.filter((part): part is string => part !== null).join(' · '));

  const label = slot.name ?? numberLabel(view.index);
  view.clip.classList.toggle('locked', main);
  view.clipLock.toggleAttribute('hidden', !main);
  if (main) {
    // The main output sets the clock: its clip cannot be moved.
    setAttr(view.clip, 'role', 'img');
    setAttr(view.clip, 'aria-label', t('clipMain', { name: label }));
    setAttr(view.clip, 'title', t('clockHint'));
    for (const name of ['tabindex', 'aria-orientation', 'aria-valuemin', 'aria-valuemax', 'aria-valuenow', 'aria-valuetext']) {
      if (view.clip.hasAttribute(name)) view.clip.removeAttribute(name);
    }
  } else {
    setAttr(view.clip, 'role', 'slider');
    setAttr(view.clip, 'tabindex', '0');
    setAttr(view.clip, 'aria-orientation', 'horizontal');
    setAttr(view.clip, 'title', t('clipDragHint'));
    setAttr(view.clip, 'aria-label', t('clipStart', { name: label, value: formatStart(startMs) }));
    setAttr(view.clip, 'aria-valuemin', String(-limitMs));
    setAttr(view.clip, 'aria-valuemax', String(limitMs));
    setAttr(view.clip, 'aria-valuenow', String(startMs));
    setAttr(view.clip, 'aria-valuetext', formatStart(startMs));
  }
}

/** The choice for the best picture there is; the others are numbers of lines. */
const BEST = 'best';
/** The resolution being changed to; null while none is. Fetching the other picture takes a while. */
let qualityPending: string | null = null;

/** Speed and resolution in the player, and the resolution in the settings. */
function renderChoices(current: PlayerState | null, force: boolean): void {
  if (current === null) return;
  const speeds = SPEEDS.includes(current.speed) ? SPEEDS : [...SPEEDS, current.speed].sort((a, b) => a - b);
  const decimal = (speed: number): string => speed.toLocaleString(locale());
  syncSelect(speedSelect, speeds.map((speed) => ({ value: String(speed), label: `${decimal(speed)}×` })), String(current.speed), force);
  speedSelect.disabled = current.live;

  const limit = current.maxHeight;
  const main = mainSlot(current);
  qualitySelect.hidden = !(main?.fetched === true && main.hasVideo);
  if (main && !qualitySelect.hidden) {
    const heights = heightChoices(main.heights, limit);
    const best = main.heights.length > 0 ? t('qualityBestOf', { height: heights[0] ?? '' }) : t('qualityBest');
    const options = [{ value: BEST, label: best }, ...heights.map((height) => ({ value: String(height), label: `${height}p` }))];
    const shown = limit === null ? BEST : String(main.height ?? limit);
    syncSelect(qualitySelect, options, qualityPending ?? shown, force);
    qualitySelect.disabled = qualityPending !== null;
    const label = t(qualityPending === null ? 'quality' : 'qualityChanging');
    setAttr(qualitySelect, 'title', label);
    setAttr(qualitySelect, 'aria-label', label);
  }
  const limits = heightChoices([], limit).map((height) => ({ value: String(height), label: t('qualityUpTo', { height }) }));
  syncSelect(maxHeightSelect, [{ value: BEST, label: t('qualityBest') }, ...limits], qualityPending ?? (limit === null ? BEST : String(limit)), force);
  maxHeightSelect.disabled = qualityPending !== null;
  const rate = current.maxSound;
  const rates = [...new Set([...SOUND_RATES, ...(rate === null ? [] : [rate])])].sort((a, b) => b - a);
  syncSelect(maxSoundSelect, [{ value: BEST, label: t('qualityBest') }, ...rates.map((one) => ({ value: String(one), label: t('soundUpTo', { rate: one }) }))], rate === null ? BEST : String(rate), force);
  maxSoundSelect.disabled = false;
}

speedSelect.addEventListener('change', () => void run(() => backend.setSpeed(Number(speedSelect.value))));
/** Sound qualities to choose from, in kbit/s: what sites usually have. */
const SOUND_RATES = [128, 64];
maxSoundSelect.addEventListener('change', () => void run(() => backend.setMaxSound(maxSoundSelect.value === BEST ? null : Number(maxSoundSelect.value))));

for (const select of [qualitySelect, maxHeightSelect]) {
  select.addEventListener('change', () => {
    const { value } = select;
    qualityPending = value;
    render();
    void run(() => backend.setMaxHeight(value === BEST ? null : Number(value)), true).finally(() => {
      qualityPending = null;
      render(true);
    });
  });
}

function renderTransport(current: PlayerState): void {
  const hasFile = mainSlot(current)?.path != null;
  playButton.disabled = !hasFile;
  stopButton.disabled = !hasFile;
  positionInput.disabled = !hasFile;
  skipBackButton.disabled = skipAheadButton.disabled = !hasFile;
  generalVolume.disabled = false;
  if (!generalVolumeInUse()) generalVolume.value = String(Math.round(current.volume));
  setText(generalVolumeOut, `${generalVolume.valueAsNumber} %`);
  // One button for both; the style sheet shows the icon that fits the class.
  const playLabel = current.playing ? t('pause') : t('play');
  playButton.classList.toggle('playing', current.playing);
  setAttr(playButton, 'aria-label', playLabel);
  setAttr(playButton, 'title', playLabel);

  const duration = totalDuration(current);
  const position = Math.min(Math.max(Number.isFinite(current.position) ? current.position : 0, 0), duration);
  setAttr(positionInput, 'max', String(duration));
  // Whole seconds are fine for a film; a short clip needs finer steps.
  setAttr(positionInput, 'step', duration > 120 ? '1' : '0.1');
  const held = positionInUse();
  if (!held) positionInput.value = String(scrub ? scrub.seconds : position);
  const shown = scrub ? scrub.seconds : held ? positionInput.valueAsNumber : position;
  // A live stream has no end; its length is only what has been played so far.
  liveTag.hidden = !current.live;
  setText(timeText, timeReadout(shown, duration, current.live));
  setText($('#queue-now-time'), timeReadout(shown, duration, current.live));
  const spoken = current.live
    ? t('timeLive', { time: formatTime(shown) })
    : t('timeOf', { time: formatTime(shown), total: formatTime(duration) });
  setAttr(positionInput, 'aria-valuetext', spoken);
  for (const slider of [positionInput, generalVolume]) showShare(slider);
}

/** Colours the part of a slider before its thumb. */
function showShare(slider: HTMLInputElement): void {
  const max = Number(slider.max);
  slider.style.setProperty('--share', `${max > 0 ? (slider.valueAsNumber / max) * 100 : 0}%`);
}

let remoteUrlSignature = '';
let remoteAddressSignature = '';

function renderRemote(): void {
  remoteInput.disabled = remote === null;
  remoteInput.checked = remote?.enabled ?? false;
  remoteAddress.disabled = remotePort.disabled = remote === null;
  if (remote !== null) {
    const choices = addressChoices(remote.addresses, remote.address);
    const addressSignature = choices.map((choice) => choice.value).join('\n');
    // An open list must not be rebuilt under the pointer.
    if (addressSignature !== remoteAddressSignature) {
      remoteAddressSignature = addressSignature;
      remoteAddress.replaceChildren(...choices.map((choice) => new Option(choice.label, choice.value)));
    }
    remoteAddress.value = remote.address;
    // What is being typed stays.
    if (document.activeElement !== remotePort) remotePort.value = String(remote.port);
    setText(remoteReach, reachHint(remote.address));
  }
  remoteHttps.disabled = remoteLogin.disabled = remote === null;
  remoteHttps.checked = remote?.https ?? false;
  const ownFiles = ownFilesWanted || !!remote?.certificateFile;
  certificateBox.hidden = !remoteHttps.checked;
  certificateSource.value = ownFiles ? 'files' : 'generated';
  certificateForm.hidden = !ownFiles;
  keyFile.placeholder = t('keyInCertificate');
  const filesSignature = `${remote?.certificateFile ?? ''}\n${remote?.keyFile ?? ''}`;
  // Only what was saved anew goes into the fields; what is being typed stays.
  if (remote?.certificateFile && filesSignature !== certificateSignature) {
    certificateSignature = filesSignature;
    certificateFile.value = remote.certificateFile;
    keyFile.value = remote.keyFile ?? '';
  }
  const login = remote?.login ?? false;
  remoteLogin.checked = login || loginWanted;
  loginForm.hidden = !remoteLogin.checked;
  if (login && document.activeElement !== loginUser) loginUser.value = remote?.user ?? '';
  loginPassword.placeholder = remote?.hasPassword ? t('passwordKept') : '';
  loginPlain.hidden = !remoteLogin.checked || remoteHttps.checked;
  remoteNoLogin.hidden = login;
  const urls = remote?.enabled ? remote.urls : [];
  remoteDetails.hidden = urls.length === 0;
  const signature = urls.join('\n');
  // Rebuilding the list would drop a text selection the user just made.
  if (signature !== remoteUrlSignature) {
    remoteUrlSignature = signature;
    remoteUrls.replaceChildren(
      ...urls.map((url) => {
        const item = document.createElement('li');
        // A click opens the remote control in this machine's browser.
        const address = document.createElement('a');
        address.href = url;
        address.textContent = url;
        address.title = t('openInBrowser');
        address.addEventListener('click', (event) => {
          event.preventDefault();
          void backend.openRemote(url).then(
            () => setText(remoteError, ''),
            (error: unknown) => setText(remoteError, error instanceof Error ? error.message : String(error)),
          );
        });
        item.append(address);
        return item;
      }),
    );
  }
  setText(remoteError, remote?.error ?? '');
}

function renderTools(): void {
  const status = (name: 'mpv' | 'ytdlp'): string => {
    if (fetching === name) return t('toolFetching');
    if (tools === null) return t('toolLooking');
    const { version, origin, file } = tools[name];
    if (origin === 'own' && file !== null) return version === null ? t('toolMissingOwn', { file }) : t('toolVersionOwn', { version, file });
    return version === null ? t('toolMissing') : t('toolVersion', { version });
  };
  setText(mpvStatus, status('mpv'));
  setText(ytdlpStatus, status('ytdlp'));
  const busy = fetching !== null;
  const noMpv = tools !== null && tools.mpv.version === null;
  mpvMissing.hidden = !noMpv;
  // On Windows no package manager is spoken of.
  const packaged = !navigator.userAgent.includes('Windows');
  if (noMpv) {
    const origin = tools?.mpv.origin;
    setText(mpvMissing, t(origin === 'app' ? 'mpvMissingFetch' : origin === 'pc' && packaged ? 'mpvMissingInstall' : 'mpvMissingChoose'));
  }
  ytdlpMissing.hidden = !(tools !== null && tools.ytdlp.version === null);
  for (const [name, select, fetchButton, ownButton, removeButton] of [
    ['mpv', mpvOrigin, fetchMpvButton, ownMpvButton, removeMpvButton],
    ['ytdlp', ytdlpOrigin, fetchYtdlpButton, ownYtdlpButton, removeYtdlpButton],
  ] as const) {
    const tool = tools?.[name];
    const missing = tool?.version === null;
    for (const option of select.options) if (option.value === 'app') option.hidden = option.disabled = tool?.fetchable === false;
    if (tool) select.value = tool.origin;
    const fromApp = tool?.origin === 'app';
    // Fetched anew only once a look has found a newer one; one from elsewhere is left to whoever installed it.
    fetchButton.hidden = !(fromApp && (missing || toolsNews?.[name]?.newer === true));
    setText(fetchButton, t(missing ? 'download' : 'update'));
    removeButton.hidden = !fromApp || missing;
    ownButton.hidden = tool?.origin !== 'own';
    select.disabled = busy || tool === undefined;
    fetchButton.disabled = ownButton.disabled = removeButton.disabled = busy;
  }
  setText(mpvNews, toolNewsText(toolsNews?.mpv, toolsLooking, packaged && tools?.mpv.origin === 'pc' ? 'package' : tools?.mpv.origin === 'app' ? 'build' : 'app'));
  setText(ytdlpNews, toolNewsText(toolsNews?.ytdlp, toolsLooking, packaged && tools?.ytdlp.origin === 'pc' ? 'package' : 'app'));
  mpvNews.classList.toggle('news', !toolsLooking && toolsNews?.mpv?.newer === true);
  ytdlpNews.classList.toggle('news', !toolsLooking && toolsNews?.ytdlp?.newer === true);
  for (const button of checkToolButtons) button.disabled = busy || toolsLooking || tools === null;
  renderBanner();
}

async function changeTools(name: 'mpv' | 'ytdlp' | null, request: () => Promise<Tools>, about: 'mpv' | 'ytdlp' | null = name): Promise<void> {
  fetching = name;
  const errorBox = about === null ? toolsError : toolErrors[about];
  for (const box of [toolsError, toolErrors.mpv, toolErrors.ytdlp]) setText(box, '');
  renderTools();
  try {
    tools = await request();
  } catch (error) {
    // Nothing has changed: what was found stays, and with it the button to try again.
    setText(errorBox, errorMessage(error));
    fetching = null;
    renderTools();
    return;
  }
  fetching = null;
  // What was found before is about the programs as they were.
  const looked = toolsNews !== null;
  toolsNews = null;
  renderTools();
  if (name !== null && looked) void lookForTools(true);
}

/** Asks for the newest programs. `quiet`: at the start, where no connection is nothing to report. */
async function lookForTools(quiet: boolean, about: 'mpv' | 'ytdlp' = 'mpv'): Promise<void> {
  if (toolsLooking) return;
  toolsLooking = true;
  if (!quiet) for (const box of [toolsError, toolErrors.mpv, toolErrors.ytdlp]) setText(box, '');
  renderTools();
  try {
    toolsNews = await backend.checkTools();
  } catch (error) {
    if (!quiet) setText(toolErrors[about], errorMessage(error));
  }
  toolsLooking = false;
  renderTools();
}

function renderUpdate(): void {
  if (appInfo !== null) {
    setText(appVersion, t('appVersion', { version: appInfo.version }));
    checkUpdatesInput.checked = appInfo.checkUpdates;
    previewUpdatesInput.checked = appInfo.previewUpdates;
  }
  const newer = update?.newer ?? false;
  const installing = updateProgress !== null;
  checkUpdateButton.disabled = updateLooking || installing;
  previewUpdatesInput.disabled = updateLooking || installing;
  openUpdateButton.hidden = !newer;
  for (const button of [installUpdateButton, noticeInstallButton]) {
    button.hidden = !(newer && update?.installable === true);
    button.disabled = installing;
  }
  const texts = updateTexts({ update, looking: updateLooking, error: updateError, progress: updateProgress });
  setText(updateStatus, texts.status);
  updateStatus.classList.toggle('news', newer);
  updateStatus.classList.toggle('failed', updateError !== '' && !installing);
  updateProgressBar.hidden = !installing;
  // Without a value the bar runs: the installer is there and being installed.
  if (updateProgress !== null && updateProgress < 100) updateProgressBar.value = updateProgress;
  else updateProgressBar.removeAttribute('value');
  updateNotice.hidden = !newer || updateNoticeClosed;
  // A failure is told where the button was pressed, too.
  setText(updateNoticeText, texts.notice);
}

/** Asks for the newest version. `quiet`: at the start, where no connection is nothing to report. */
async function lookForUpdate(quiet: boolean): Promise<void> {
  updateLooking = true;
  updateError = '';
  renderUpdate();
  try {
    update = await backend.checkUpdate();
    updateNoticeClosed = false;
  } catch (error) {
    if (!quiet) updateError = errorMessage(error);
  }
  updateLooking = false;
  renderUpdate();
}

async function installUpdate(): Promise<void> {
  if (updateProgress !== null) return;
  updateError = '';
  updateProgress = 0;
  renderUpdate();
  try {
    // The app restarts; what follows only happens if it does not.
    await backend.installUpdate((percent) => {
      if (updateProgress === null) return;
      updateProgress = percent;
      renderUpdate();
    });
  } catch (error) {
    updateError = errorMessage(error);
    updateProgress = null;
    renderUpdate();
  }
}

function openUpdate(): void {
  void backend.openProject(update?.url ?? null).catch(reportError);
}

/** Browser only: whether this device shows the picture, kept for next time. */
const PICTURE_HIDDEN_KEY = 'audiosyncroute.pictureHidden';

function rememberedPictureHidden(): boolean {
  try {
    return localStorage.getItem(PICTURE_HIDDEN_KEY) === 'true';
  } catch {
    // Storage can be switched off; then the picture shows.
    return false;
  }
}

let pictureHidden = !backend.isDesktop && rememberedPictureHidden();
/** Browser only: the picture in a browser window of its own. */
const pictureLink = backend.isDesktop ? null : linkPictureWindows(() => render());
/** On a phone a window of its own would only be another tab over this one. */
const canDetachInBrowser = !backend.isDesktop && !window.matchMedia('(pointer: coarse)').matches;

if (pictureLink !== null) {
  detachButton.addEventListener('click', () => {
    if (pictureLink.detached) pictureLink.close();
    else openBrowserWindow();
  });
  hidePictureButton.addEventListener('click', () => {
    if (backend.isDesktop) return;
    pictureHidden = !pictureHidden;
    try {
      localStorage.setItem(PICTURE_HIDDEN_KEY, String(pictureHidden));
    } catch {
      // Not being able to remember the choice is no reason to fail.
    }
    render();
  });
}

function openBrowserWindow(): void {
  if (pictureLink?.open() === false) reportError(new Error(t('pictureWindowBlocked')));
}

/** The controls: over the picture in a browser, below it in the app, where the picture covers the page. */
const pictureControlsBar = $('#picture-controls');
const pictureControls = createPictureControls(pictureControlsBar, {
  run: (command) => void run(command),
  toggleFull: (onlyLeave) => fillScreen(onlyLeave),
  takeControl: () => setControl(true),
  stop: () => void run(backend.stop),
});

/** Whether the picture's controls are in view; without a picture there are none. */
let pictureControlsSeen = false;

/** The bar at the bottom stands in for the picture's controls: there is always one of the two. */
function showTransport(): void {
  // The settings are not about playback.
  transportBar.hidden = shownView !== 'playback' || (pictureControlsSeen && !pictureControlsBar.hidden);
}
new IntersectionObserver(
  (entries) => {
    pictureControlsSeen = (entries[entries.length - 1]?.intersectionRatio ?? 0) >= 0.9;
    showTransport();
  },
  { threshold: [0, 0.9, 1] },
).observe(pictureControlsBar);
/** Where the page ends that is not covered. */
const lowerEdge = (): number => (transportBar.hidden ? window.innerHeight : transportBar.getBoundingClientRect().top);
pictureBox.classList.toggle('bar-below', backend.isDesktop);

/** The box and not the video fills the screen, so that the controls come along. */
function fillScreen(onlyLeave = false): void {
  if (backend.isDesktop) {
    if (!onlyLeave) void backend.fillScreenWithPicture().catch(reportError);
    return;
  }
  toggleFullscreen(pictureBox, pictureVideo, onlyLeave);
}

if (!backend.isDesktop) {
  hideWhenIdle(pictureBox);
  fillScreenButton.addEventListener('click', () => fillScreen());
  window.addEventListener(
    'keydown',
    (event) => {
      if (document.fullscreenElement !== pictureBox || !pictureControls.key(event)) return;
      event.preventDefault();
      event.stopPropagation();
    },
    true,
  );
}

const idlePicture = createIdlePicture($('#idle-picture'));

let pictureTilesSignature = '';

/** A tile that stands for a picture window, with a button that closes it if it can be. */
function pictureTile(label: string, closeLabel: string, close: (() => void) | null): HTMLElement {
  const box = document.createElement('div');
  box.className = 'picture-tile';
  const name = document.createElement('span');
  name.textContent = label;
  box.append(name);
  if (close === null) return box;
  const button = document.createElement('button');
  button.type = 'button';
  button.className = 'close';
  button.textContent = '×';
  button.title = closeLabel;
  button.setAttribute('aria-label', closeLabel);
  button.addEventListener('click', close);
  box.append(button);
  return box;
}

/** The browser's picture windows as tiles, and one that opens another. Tells whether any is open. */
function renderBrowserTiles(current: PlayerState | null): boolean {
  const windows = pictureLink?.windows ?? [];
  const shown = windows.length > 0;
  pictureTiles.hidden = !shown;
  const film = mainSlot(current)?.path != null;
  const signature = JSON.stringify([getLanguage(), windows, film]);
  if (signature === pictureTilesSignature) return shown;
  pictureTilesSignature = signature;
  const tiles = windows.map((id, index) => {
    const n = index + 1;
    const tile = pictureTile(t('pictureWindow', { n }), t('closePictureWindow', { n }), () => pictureLink?.close(id));
    tile.title = t('pictureElsewhereBrowser');
    return tile;
  });
  if (shown) {
    const full = windows.length >= MAX_PICTURE_WINDOWS;
    const hint = t(full ? 'addPictureTooMany' : film ? 'addPictureHint' : 'addPictureNoFilm');
    tiles.push(addPictureTile(hint, full || !film, openBrowserWindow));
  }
  pictureTiles.replaceChildren(...tiles);
  return shown;
}

/** The dashed tile that opens another picture window. */
function addPictureTile(hint: string, disabled: boolean, open: () => void): HTMLButtonElement {
  const add = document.createElement('button');
  add.type = 'button';
  add.className = 'picture-tile add';
  add.title = hint;
  add.disabled = disabled;
  const plus = document.createElement('span');
  plus.className = 'plus';
  plus.setAttribute('aria-hidden', 'true');
  plus.textContent = '+';
  const text = document.createElement('span');
  text.textContent = t('addPicture');
  add.append(plus, text);
  add.addEventListener('click', open);
  return add;
}

/**
 * The picture windows as tiles, each with a button that closes it, and one
 * tile that opens another. Offered while the picture is in a window of its
 * own, and kept for as long as further windows are open. Tells whether they
 * stand in the picture's box, in the place of its note.
 */
function renderPictureTiles(current: PlayerState | null): boolean {
  const main = mainSlot(current);
  const film = current !== null && current.showVideo && main?.hasVideo === true;
  // Any other stream would be fetched once more per window, and not arrive at the same moment.
  const possible = film && (!main.isStream || main.fetched);
  const shown =
    backend.isDesktop && current !== null && (current.pictures.length > 0 || pictureDetached || (film && !pictureEmbedded));
  pictureTiles.hidden = !shown;
  if (!shown) return false;
  // The app lays the picture over the box, so with it there they go below.
  const inside = pictureDetached || !pictureEmbedded;
  const place = inside ? pictureBox : picturePanel;
  if (pictureTiles.parentElement !== place) place.append(pictureTiles);
  const ids = current.pictures.map((picture) => picture.id);
  const signature = JSON.stringify([getLanguage(), pictureEmbedded, pictureDetached, ids, film, possible, sourcesBusy()]);
  if (signature === pictureTilesSignature) return inside;
  pictureTilesSignature = signature;
  const tilesNow: HTMLElement[] = [];
  // Also before a film is there: the window is open, and this is the way back and to further ones.
  if (inside && (film || pictureDetached)) {
    // Where the app cannot show the picture itself, it has nowhere to go back to.
    const back = pictureEmbedded ? () => void backend.setPictureDetached(false).catch(reportError) : null;
    const main = pictureTile(t('pictureWindow', { n: 1 }), t('mainPictureBack'), back);
    main.title = t('pictureElsewhere');
    tilesNow.push(main);
  }
  for (const id of ids) {
    tilesNow.push(
      pictureTile(t('pictureWindow', { n: id }), t('closePictureWindow', { n: id }), () => void run(() => backend.removePicture(id))),
    );
  }
  const full = ids.length >= MAX_PICTURES;
  const hint = t(!film ? 'addPictureNoFilm' : !possible ? 'addPictureNoStream' : full ? 'addPictureTooMany' : 'addPictureHint');
  tilesNow.push(addPictureTile(hint, !possible || full || sourcesBusy(), () => void run(backend.addPicture, true)));
  pictureTiles.replaceChildren(...tilesNow);
  return inside;
}

/** As many further picture windows as the app opens: `MAX_PICTURES` in `player.rs`. */
const MAX_PICTURES = 4;

/** How far a video is that the app fetches. */
function renderDownload(current: PlayerState | null): void {
  const download = current?.download ?? null;
  downloadBox.hidden = download === null;
  if (download === null) return;
  const { percent, waiting } = download;
  if (percent === null) downloadBar.removeAttribute('value');
  else downloadBar.value = percent;
  setText(
    downloadText,
    percent !== null ? t('downloadRunning', { percent }) : t(waiting ? 'downloadAsking' : 'downloadRunningNoSize'),
  );
  // Once it plays there is nothing to give up; clearing the outputs ends it.
  downloadCancel.hidden = !waiting;
}
downloadCancel.addEventListener('click', () => void run(backend.cancelDownload));

/** The three ways to open something, and what is loaded. */
function renderSource(current: PlayerState | null): void {
  const busy = sourcesBusy();
  for (const button of [openFilmButton, openFilesButton, openStreamButton]) button.disabled = current === null || busy;
  setAttr(openSummary, 'aria-disabled', String(current === null || busy));
  if (busy) openMenu.open = false;
  // The preview always carries the title. Its picture is there from the
  // start, not only once a film is loaded, unless it is switched off.
  const inBrowserWindow = pictureLink?.detached === true;
  // Hidden or in its own window, the picture is not loaded here as well.
  const browserView = browserPicture?.update(pictureHidden || inBrowserWindow ? null : current) ?? 'none';
  const tilesInside = backend.isDesktop ? renderPictureTiles(current) : renderBrowserTiles(current);
  const main = mainSlot(current);
  // Music, or what is live and cannot be shown in a browser. In the app mpv shows what has a picture.
  const noPicture = main?.path != null && (!main.hasVideo || (!backend.isDesktop && current?.live === true));
  const idle = noPicture && !tilesInside && (backend.isDesktop ? pictureEmbedded && current?.showVideo === true : !pictureHidden && browserView === 'none');
  pictureBox.hidden = !idle && !tilesInside && (backend.isDesktop ? !(pictureEmbedded && current !== null && current.showVideo) : browserView === 'none');
  pictureNote.hidden = tilesInside || idle;
  renderDownload(current);
  pictureBox.classList.toggle('detached', tilesInside || browserView === 'unplayable' || browserView === 'fetching' || browserView === 'failed');
  const forBrowser = !backend.isDesktop && pictureSource(current) !== null;
  // Hidden with the picture it would let the eye slip away from under the pointer.
  detachButton.disabled = backend.isDesktop && pictureBox.hidden;
  detachButton.hidden = backend.isDesktop ? !pictureEmbedded : !inBrowserWindow && !(canDetachInBrowser && (forBrowser || noPicture));
  // In the window the eye is the setting itself, in a browser it is this device's own choice.
  const hidden = backend.isDesktop ? current?.showVideo === false : pictureHidden;
  hidePictureButton.hidden = backend.isDesktop ? !pictureEmbedded || current === null : !(forBrowser || noPicture) || inBrowserWindow;
  setAttr(hidePictureButton, 'aria-pressed', String(hidden));
  const hideLabel = backend.isDesktop ? t(hidden ? 'unhidePictureAll' : 'hidePictureAll') : t(hidden ? 'unhidePicture' : 'hidePicture');
  setAttr(hidePictureButton, 'aria-label', hideLabel);
  setAttr(hidePictureButton, 'title', hideLabel);
  fillScreenButton.hidden = backend.isDesktop || (!idle && browserView !== 'showing' && browserView !== 'loading') || !canFillScreen(pictureVideo);
  // Only over what is shown here; in the app a picture elsewhere has its own.
  pictureControlsBar.hidden = tilesInside || main?.path == null || (backend.isDesktop ? pictureDetached : !idle && browserView !== 'showing');
  showTransport();
  pictureControls.canFill = backend.isDesktop ? main?.hasVideo === true : canFillScreen(pictureVideo);
  if (current !== null) pictureControls.show(current, controlling() ? 'active' : current.allowControl ? 'watching' : 'locked');
  // The film is gone or the picture moved away: no black screen.
  if (pictureBox.hidden && document.fullscreenElement === pictureBox) void document.exitFullscreen();
  // Once the box has its size.
  idlePicture.show(idle ? current : null);
  setAttr(detachButton, 'aria-pressed', String(pictureDetached || inBrowserWindow));
  const detachLabel = (pictureLink?.windows.length ?? 0) > 1 ? t('attachPictureAll') : pictureDetached || inBrowserWindow ? t('attachPicture') : t('detachPicture');
  setAttr(detachButton, 'aria-label', detachLabel);
  setAttr(detachButton, 'title', detachLabel);
  if (backend.isDesktop) pictureBox.classList.toggle('detached', pictureDetached || tilesInside);
  // Without a source the browser has nothing to say or show, but a window of its own must stay within reach.
  picturePanel.hidden = !backend.isDesktop && progress === null && main?.path == null && !inBrowserWindow;
  setText(
    pictureNote,
    browserView !== 'none' ? pictureViewText(browserView) : pictureDetached ? t('pictureElsewhere') : main?.hasVideo === true ? '' : main?.path == null ? t('pictureHere') : t('noPicture'),
  );
  showWaveformInput.disabled = current === null;
  if (current !== null && !showWaveformPending) showWaveformInput.checked = current.showWaveform;
  allowListeningInput.disabled = current === null;
  allowPictureInput.disabled = current === null;
  allowUploadInput.disabled = current === null;
  if (current !== null && !allowUploadPending) allowUploadInput.checked = current.allowUpload;
  if (current !== null) renderMaxUpload(current);
  allowControlInput.disabled = current === null;
  if (current !== null && !allowControlPending) allowControlInput.checked = current.allowControl;
  if (current !== null && !allowPicturePending) allowPictureInput.checked = current.allowPicture;
  if (current !== null && !allowListeningPending) allowListeningInput.checked = current.allowListening;
  languageInput.disabled = current === null;
  if (current !== null && !languagePending && languageInput.value !== current.language) languageInput.value = current.language;
  sourceBusy.hidden = progress === null;
  $('#pool-spinner').hidden = !readingPlaylist;
  setText($('#pool-busy'), readingPlaylist ? t('playlistReading') : '');
  setAttr(picturePanel, 'aria-busy', String(progress !== null));
  if (current === null) return;

  const first = mainSlot(current);
  setText(sourceName, progress ?? sourceLabel(first));
  sourceName.title = progress === null ? (first?.path ?? '') : '';
  sourceStreamTag.hidden = progress !== null || !(first?.path != null && first.isStream);
  sourceLiveTag.hidden = progress !== null || !current.live;
}

/**
 * Shows the current state. Safe to call at any time and as often as needed.
 * `force` also updates controls that have the focus; it is used after a
 * command, when the backend's answer must win over what the control shows.
 */
function render(force = false): void {
  renderBanner();
  const current = state;
  listening?.render(current);
  renderSource(current);
  renderSetup();
  if (current === null) return;

  syncSlotViews(current.slots.length);
  current.slots.forEach((slot, index) => renderSlot(slotViews[index], slot, current, force));

  addSlotButton.hidden = current.slots.length >= MAX_OUTPUTS;
  addSlotButton.disabled = sourcesBusy();

  // Hidden lanes have no width to measure; they are laid out when they show again.
  if (shownView === 'playback') renderTimeline(current);
  syncGraph.render(current, outputLabel);
  renderTransport(current);
  renderChoices(current, force);
  renderPool(current);
  renderControl(current);
}

// ---- Source, outputs, devices ----

// The three ways sit in one menu. It closes once a way is chosen, on Escape
// and on a click elsewhere, and stays shut while something is loading.
openSummary.addEventListener('click', (event) => {
  if (openSummary.getAttribute('aria-disabled') === 'true') event.preventDefault();
});
for (const button of [openFilmButton, openFilesButton, openStreamButton]) {
  button.addEventListener('click', () => {
    openMenu.open = false;
  });
}
setupSummary.addEventListener('click', (event) => {
  if (setupSummary.getAttribute('aria-disabled') === 'true') event.preventDefault();
});
for (const button of [saveSetupButton, loadSetupButton]) {
  button.addEventListener('click', () => {
    setupMenu.open = false;
  });
}
const menus: [HTMLDetailsElement, HTMLElement][] = [
  [openMenu, openSummary],
  [setupMenu, setupSummary],
];
for (const [menu, summary] of menus) {
  document.addEventListener('click', (event) => {
    if (menu.open && event.target instanceof Node && !menu.contains(event.target)) menu.open = false;
  });
  menu.addEventListener('keydown', (event) => {
    if (event.key === 'Escape' && menu.open) {
      menu.open = false;
      summary.focus();
      event.stopPropagation();
    }
  });
  menu.addEventListener('toggle', () => {
    // One at a time, and a half-given reset is forgotten.
    if (menu.open) for (const [other] of menus) if (other !== menu) other.open = false;
    disarmReset();
  });
}

/** How long the reset waits for its second press. */
const RESET_CONFIRM_MS = 4000;
let resetArmed = false;
let resetTimer: number | undefined;

function disarmReset(): void {
  window.clearTimeout(resetTimer);
  resetArmed = false;
  resetButton.classList.remove('confirm');
  setText(resetLabel, t('resetAll'));
}

// Everything loaded goes, so the first press only asks.
resetButton.addEventListener('click', () => {
  if (!resetArmed) {
    resetArmed = true;
    resetButton.classList.add('confirm');
    setText(resetLabel, t('resetConfirm'));
    resetTimer = window.setTimeout(disarmReset, RESET_CONFIRM_MS);
    return;
  }
  setupMenu.open = false;
  void run(backend.reset, true).finally(() => {
    for (const view of slotViews) clearTestStatus(view);
    render();
  });
});

// ---- Picture ----

/** A change of the picture setting is on its way; polls must not flip the box back meanwhile. */
let showVideoPending = false;
if (backend.isDesktop) hidePictureButton.addEventListener('click', () => {
  if (state === null || showVideoPending) return;
  const show = !state.showVideo;
  showVideoPending = true;
  // Switched off, a window without a picture would be left over.
  if (!show && pictureDetached) void backend.setPictureDetached(false).catch(reportError);
  void run(() => backend.setShowVideo(show)).finally(() => {
    showVideoPending = false;
    render();
  });
});

// ---- Language ----

/** Where the language is kept, so that the page opens in it before the app has answered. */
const LANGUAGE_KEY = 'audiosyncroute.language';

function rememberedLanguage(): Language | null {
  try {
    const stored = localStorage.getItem(LANGUAGE_KEY);
    return isLanguage(stored) ? stored : null;
  } catch {
    // Storage can be switched off; then the page starts in German.
    return null;
  }
}

/**
 * Switches every text of the page. Texts that depend on the state are
 * written by the next `render`, which every caller lets follow.
 */
function applyLanguage(next: Language): void {
  setLanguage(next);
  try {
    localStorage.setItem(LANGUAGE_KEY, next);
  } catch {
    // Not being able to remember the language is no reason to fail.
  }
  document.documentElement.lang = next;
  translatePage(document);
  // Outputs added later are made from the template.
  translatePage(slotTemplate.content);
  // These lists carry texts but are only rebuilt when their signature changes.
  remoteAddressSignature = '';
  remoteUrlSignature = '';
  renderRemote();
  renderTools();
  renderUpdate();
}

/** As `showVideoPending`, for the language. */
let languagePending = false;
languageInput.addEventListener('change', () => {
  const chosen = languageInput.value;
  if (!isLanguage(chosen)) return;
  languagePending = true;
  void run(() => backend.setLanguage(chosen)).finally(() => {
    languagePending = false;
    render(true);
  });
});

/** As `showVideoPending`, for the permission to show the picture in the browser. */
let allowPicturePending = false;
allowPictureInput.addEventListener('change', () => {
  const allow = allowPictureInput.checked;
  allowPicturePending = true;
  void run(() => backend.setAllowPicture(allow)).finally(() => {
    allowPicturePending = false;
    render();
  });
});

/** As `showVideoPending`, for the permission to upload from the browser. */
let allowUploadPending = false;
allowUploadInput.addEventListener('change', () => {
  const allow = allowUploadInput.checked;
  allowUploadPending = true;
  void run(() => backend.setAllowUpload(allow)).finally(() => {
    allowUploadPending = false;
    render();
  });
});

let maxUploadPending = false;
maxUploadSelect.addEventListener('change', () => {
  maxUploadPending = true;
  void run(() => backend.setMaxUpload(Number(maxUploadSelect.value))).finally(() => {
    maxUploadPending = false;
    render();
  });
});

function renderMaxUpload(current: PlayerState): void {
  maxUploadSelect.disabled = !current.allowUpload;
  if (maxUploadPending) return;
  const chosen = current.maxUpload === null ? 0 : gigabytes(current.maxUpload);
  const signature = `${getLanguage()} ${chosen}`;
  if (maxUploadSelect.dataset.shown === signature) return;
  maxUploadSelect.dataset.shown = signature;
  const sizes = [...new Set([1, 2, 5, 10, 25, 50, chosen])].filter((size) => size > 0).sort((a, b) => a - b);
  maxUploadSelect.replaceChildren(...sizes.map((size) => new Option(`${size} GB`, String(size))), new Option(t('maxUploadAny'), '0'));
  maxUploadSelect.value = String(chosen);
}

/** As `showVideoPending`, for the permission to steer from the browser. */
let allowControlPending = false;
allowControlInput.addEventListener('change', () => {
  const allow = allowControlInput.checked;
  allowControlPending = true;
  void run(() => backend.setAllowControl(allow)).finally(() => {
    allowControlPending = false;
    render();
  });
});

/** As `showVideoPending`, for the permission to listen in the browser. */
let allowListeningPending = false;
allowListeningInput.addEventListener('change', () => {
  const allow = allowListeningInput.checked;
  allowListeningPending = true;
  void run(() => backend.setAllowListening(allow)).finally(() => {
    allowListeningPending = false;
    render();
  });
});

/** As `showVideoPending`, for the waveform setting. */
let showWaveformPending = false;
showWaveformInput.addEventListener('change', () => {
  const show = showWaveformInput.checked;
  showWaveformPending = true;
  void run(() => backend.setShowWaveform(show)).finally(() => {
    showWaveformPending = false;
    render();
  });
});

/** Set once the app says it can draw the picture into its own window. */
let pictureEmbedded = false;
/** The picture is in a window of its own. */
let pictureDetached = false;
let reportedPicture = '';
/** Less than this many pixels of the picture in view are not worth showing. */
const PICTURE_MIN_VISIBLE = 48;

/**
 * The picture is not part of the page: the app lays a window of its own over
 * the box that keeps its place. That window covers everything, so it must go
 * while a dialog is open or a menu drops down over it, and must not reach under
 * the transport bar.
 */
function pictureRect(): backend.PictureRect {
  const none = { x: 0, y: 0, width: 0, height: 0, clipTop: 0, clipBottom: 0 };
  if (pictureDetached || pictureBox.hidden || shownView !== 'playback') return none;
  // Without a picture the box shows its note; the picture window would only cover it in black.
  if (mainSlot(state)?.hasVideo !== true) return none;
  if (document.querySelector('dialog[open]') !== null) return none;
  const box = pictureBox.getBoundingClientRect();
  for (const menu of [openMenu, setupMenu]) {
    const ways = menu.open ? menu.querySelector('.ways')?.getBoundingClientRect() : undefined;
    if (ways && ways.left < box.right && ways.right > box.left && ways.top < box.bottom && ways.bottom > box.top) return none;
  }
  // Scrolled partly out of view, the picture is cut off, not squeezed.
  const over = banner.hidden ? Infinity : banner.getBoundingClientRect().top - 6;
  const lowest = Math.min(transportBar.hidden ? Infinity : lowerEdge() - 6, over, window.innerHeight);
  const clipTop = Math.max(0, Math.round(-box.top));
  const bottom = box.bottom - pictureControlsBar.offsetHeight;
  const height = bottom - box.top;
  const clipBottom = Math.max(0, Math.round(bottom - lowest));
  if (height - clipTop - clipBottom < PICTURE_MIN_VISIBLE || box.width < PICTURE_MIN_VISIBLE) return none;
  return {
    x: Math.round(box.left),
    y: Math.round(box.top),
    width: Math.round(box.width),
    height: Math.round(height),
    clipTop,
    clipBottom,
  };
}

/** Tells the app where the picture belongs whenever that changes. */
function followPicture(): void {
  const rect = pictureRect();
  const key = `${rect.x},${rect.y},${rect.width},${rect.height},${rect.clipTop},${rect.clipBottom}`;
  if (key !== reportedPicture) {
    reportedPicture = key;
    void backend.setPictureRect(rect).catch(() => {
      // Tried again with the next change.
      reportedPicture = '';
    });
  }
  requestAnimationFrame(followPicture);
}

// One film, every output plays one of its audio tracks. Only at the computer, where it lies.
openFilmButton.hidden = !backend.isDesktop;
openFilmButton.addEventListener('click', () => {
  void ask(backend.pickFile).then((path) => openSources(path === null ? null : [path]));
});

// Files and addresses go into the pool, in the order of their names or as entered.
openFilesButton.addEventListener('click', () => {
  if (!backend.isDesktop) {
    uploadFiles.click();
    return;
  }
  void ask(backend.pickFiles).then((paths) => addSources(paths === null ? null : sortByFileName(paths)));
});
openStreamButton.addEventListener('click', () => {
  void ask(streamDialog.askPool).then(addAddresses);
});

// The new output starts with the source of the main output, which may be a slow stream.
addSlotButton.addEventListener('click', () => void changeSlots(() => backend.addSlot(), true));


// ---- Remote control (desktop only) ----

async function updateRemote(request: () => Promise<RemoteInfo>): Promise<void> {
  try {
    remote = await request();
  } catch (error) {
    // What applied before still applies; only the message is new.
    if (remote !== null) remote = { ...remote, error: errorMessage(error) };
    else remote = { enabled: false, address: '', port: 0, https: false, login: false, user: '', hasPassword: false, certificateFile: null, keyFile: null, addresses: [], urls: [], error: errorMessage(error) };
  }
  renderRemote();
  // The outputs offer "Nur für Remote" only while the remote control is on.
  render();
}

// ---- Saving the outputs to a file and loading them from one (desktop only) ----

/** How long the save button stays green after saving. */
const SAVED_OK_MS = 2500;

function renderSetup(): void {
  const off = state === null || sourcesBusy();
  saveSetupButton.disabled = loadSetupButton.disabled = resetButton.disabled = off;
  setAttr(setupSummary, 'aria-disabled', String(off));
  if (off) setupMenu.open = false;
}

async function saveSetup(): Promise<void> {
  const path = await ask(backend.pickSetupToSave);
  if (path === null) return;
  try {
    await backend.saveSetup(path);
    actionError = null;
    window.clearTimeout(savedTimer);
    setupSummary.classList.add('ok');
    savedTimer = window.setTimeout(() => setupSummary.classList.remove('ok'), SAVED_OK_MS);
  } catch (error) {
    reportError(error);
  } finally {
    render();
  }
}

async function loadSetup(): Promise<void> {
  const path = await ask(backend.pickSetupToLoad);
  if (path === null || sourcesBusy()) return;
  progress = t('loadingOutputs');
  render();
  try {
    await run(() => backend.loadSetup(path), true);
  } finally {
    progress = null;
    // Other outputs sit in the rows now, so the test results shown there are theirs no more.
    for (const view of slotViews) clearTestStatus(view);
    render();
  }
}

if (backend.isDesktop) {
  for (const way of setupMenu.querySelectorAll<HTMLElement>('[data-desktop]')) way.hidden = false;
  saveSetupButton.addEventListener('click', () => void saveSetup());
  loadSetupButton.addEventListener('click', () => void loadSetup());
  void backend.pictureEmbedded().then((embedded) => {
    pictureEmbedded = embedded;
    if (embedded) {
      render();
      requestAnimationFrame(followPicture);
      window.addEventListener('picture-detached', (event) => {
        pictureDetached = event instanceof CustomEvent && event.detail === true;
        // Back in the app, the picture needs its place told again.
        reportedPicture = '';
        render();
      });
      detachButton.addEventListener('click', () => void backend.setPictureDetached(!pictureDetached).catch(reportError));
      // The page may have been loaded anew while the picture was elsewhere.
      void backend.pictureDetached().then((detached) => {
        pictureDetached = detached;
        render();
      });
    }
  });
  languageSetting.hidden = false;
  remoteSetting.hidden = false;
  toolsSetting.hidden = false;
  $('#log-setting').hidden = false;
  const note = (what: unknown): void => void backend.logFromWindow(errorMessage(what)).catch(() => undefined);
  window.addEventListener('error', (event) => note(`${event.message} (${event.filename}:${event.lineno})`));
  window.addEventListener('unhandledrejection', (event) => note(event.reason));
  updatesBox.hidden = false;
  openProjectButton.hidden = false;
  renderTools();
  void changeTools(null, backend.getTools);
  fetchMpvButton.addEventListener('click', () => void changeTools('mpv', backend.fetchMpv));
  fetchYtdlpButton.addEventListener('click', () => void changeTools('ytdlp', backend.fetchYtdlp));
  const chooseOwn = async (name: 'mpv' | 'ytdlp'): Promise<void> => {
    const path = await backend.pickProgram();
    if (path !== null) await changeTools(null, () => backend.ownTool(name, path), name);
    // Without a file the choice stays as it was.
    else renderTools();
  };
  for (const [button, select, name] of [[ownMpvButton, mpvOrigin, 'mpv'], [ownYtdlpButton, ytdlpOrigin, 'ytdlp']] as const) {
    button.addEventListener('click', () => void chooseOwn(name));
    select.addEventListener('change', () => {
      const origin = select.value as ToolOrigin;
      if (origin === 'own' && !tools?.[name].file) void chooseOwn(name);
      else void changeTools(null, () => backend.setToolOrigin(name, origin), name);
    });
  }
  // What the programs are started with; kept when a field is left or Enter is pressed.
  const cookies = $<HTMLSelectElement>('#ytdlp-cookies');
  const ytdlpArgs = $<HTMLInputElement>('#ytdlp-args');
  const mpvArgs = $<HTMLInputElement>('#mpv-args');
  const runtime = $<HTMLSelectElement>('#ytdlp-runtime');
  const scripts = $<HTMLInputElement>('#ytdlp-scripts');
  const kept = $<HTMLSelectElement>('#kept-videos');
  const transfer = $<HTMLSelectElement>('#transfer-limit');
  const showOptions = (options: ToolOptions): void => {
    for (const browser of options.browsers) {
      if ([...cookies.options].some((option) => option.value === browser)) continue;
      cookies.add(new Option(browser.charAt(0).toUpperCase() + browser.slice(1), browser));
    }
    cookies.value = options.ytdlpCookies;
    ytdlpArgs.value = options.ytdlpArgs;
    runtime.value = options.ytdlpRuntime;
    scripts.checked = options.ytdlpScripts;
    const counts = [...new Set([0, 5, 10, 25, 50, options.keptVideos])].sort((a, b) => a - b);
    kept.replaceChildren(...counts.map((count) => new Option(count === 0 ? t('keptNone') : t('keptCount', { count }), String(count))));
    kept.value = String(options.keptVideos);
    const rates = [...new Set([0, 5, 10, 25, 50, 100, options.transferLimit])].sort((a, b) => a - b);
    transfer.replaceChildren(...rates.map((rate) => new Option(rate === 0 ? t('transferUnlimited') : t('transferUpTo', { rate }), String(rate))));
    transfer.value = String(options.transferLimit);
    mpvArgs.value = options.mpvArgs;
  };
  void backend.getToolOptions().then(showOptions).catch(reportError);
  for (const field of [cookies, ytdlpArgs, mpvArgs, runtime, scripts, kept, transfer]) {
    field.addEventListener('change', () => {
      const errorBox = toolErrors[field === mpvArgs ? 'mpv' : 'ytdlp'];
      setText(errorBox, '');
      backend
        .setToolOptions({ ytdlpCookies: cookies.value, ytdlpRuntime: runtime.value, ytdlpScripts: scripts.checked, keptVideos: Number(kept.value), transferLimit: Number(transfer.value), ytdlpArgs: ytdlpArgs.value.trim(), mpvArgs: mpvArgs.value.trim(), browsers: [] })
        .then(showOptions)
        .catch((error: unknown) => setText(errorBox, errorMessage(error)));
    });
  }
  removeMpvButton.addEventListener('click', () => void changeTools(null, backend.removeMpv, 'mpv'));
  removeYtdlpButton.addEventListener('click', () => void changeTools(null, backend.removeYtdlp, 'ytdlp'));
  checkToolButtons[0].addEventListener('click', () => void lookForTools(false, 'mpv'));
  checkToolButtons[1].addEventListener('click', () => void lookForTools(false, 'ytdlp'));
  void backend.getAppInfo().then((info) => {
    appInfo = info;
    renderUpdate();
    if (info.checkUpdates) {
      void lookForUpdate(true);
      void lookForTools(true);
    }
  }, reportError);
  // The box goes back to what is saved.
  const settingFailed = (error: unknown): void => {
    reportError(error);
    renderUpdate();
  };
  checkUpdatesInput.addEventListener('change', () => {
    void backend.setCheckUpdates(checkUpdatesInput.checked).then((info) => {
      appInfo = info;
      renderUpdate();
    }, settingFailed);
  });
  previewUpdatesInput.addEventListener('change', () => {
    void backend.setPreviewUpdates(previewUpdatesInput.checked).then((info) => {
      appInfo = info;
      // What was found before may not count any more.
      update = null;
      void lookForUpdate(false);
    }, settingFailed);
  });
  checkUpdateButton.addEventListener('click', () => void lookForUpdate(false));
  openUpdateButton.addEventListener('click', openUpdate);
  for (const button of [installUpdateButton, noticeInstallButton]) button.addEventListener('click', () => void installUpdate());
  $('#update-notice-open').addEventListener('click', openUpdate);
  $('#update-notice-close').addEventListener('click', () => {
    updateNoticeClosed = true;
    renderUpdate();
  });
  openProjectButton.addEventListener('click', () => void backend.openProject().catch(reportError));
  certificateSource.addEventListener('change', () => {
    ownFilesWanted = certificateSource.value === 'files';
    if (ownFilesWanted) {
      renderRemote();
      certificateFile.focus();
    } else if (remote?.certificateFile) {
      certificateSignature = null;
      void updateRemote(() => backend.setRemoteCertificate(null, null));
    } else {
      renderRemote();
    }
  });
  certificateForm.addEventListener('submit', (event) => {
    event.preventDefault();
    const [certificate, key] = [certificateFile.value.trim(), keyFile.value.trim()];
    void updateRemote(async () => {
      const info = await backend.setRemoteCertificate(certificate, key || null);
      // Refused files stay in the fields to be corrected.
      ownFilesWanted = info.certificateFile === null;
      return info;
    });
  });
  const pickInto = (field: HTMLInputElement, title: () => string): void => {
    void backend.pickCertificate(title()).then((path) => {
      if (path !== null) field.value = path;
    }, reportError);
  };
  $('#pick-certificate').addEventListener('click', () => pickInto(certificateFile, () => t('pickCertificateTitle')));
  $('#pick-key').addEventListener('click', () => pickInto(keyFile, () => t('pickKeyTitle')));
  // The picture only exists on the machine the app runs on.
  mediaSetting.hidden = false;
  remoteInput.addEventListener('change', () => {
    const enabled = remoteInput.checked;
    void updateRemote(() => backend.setRemote(enabled));
  });
  remoteHttps.addEventListener('change', () => {
    const https = remoteHttps.checked;
    void updateRemote(() => backend.setRemoteHttps(https));
  });
  remoteLogin.addEventListener('change', () => {
    const enabled = remoteLogin.checked;
    loginWanted = enabled && !remote?.hasPassword;
    if (loginWanted) {
      renderRemote();
      loginUser.focus();
    } else if (enabled !== remote?.login) {
      void updateRemote(() => backend.setRemoteLogin(enabled));
    } else {
      // Ticked and unticked before a password was set.
      renderRemote();
    }
  });
  loginForm.addEventListener('submit', (event) => {
    event.preventDefault();
    const next = { user: loginUser.value, password: loginPassword.value };
    void updateRemote(async () => {
      const info = await backend.setRemoteLogin(true, next);
      loginWanted = false;
      loginPassword.value = '';
      return info;
    });
  });
  const applyEndpoint = (): void => {
    const port = parsePort(remotePort.value);
    if (port === null) {
      if (remote !== null) remote = { ...remote, error: t('badPort') };
      remotePort.value = String(remote?.port ?? '');
      renderRemote();
      return;
    }
    const address = remoteAddress.value;
    if (remote !== null && address === remote.address && port === remote.port) return;
    void updateRemote(() => backend.setRemoteEndpoint(address, port));
  };
  remoteAddress.addEventListener('change', applyEndpoint);
  // Fires on Enter and when the field is left, not on every key.
  remotePort.addEventListener('change', applyEndpoint);
  renderRemote();
  void updateRemote(() => backend.getRemote());
} else {
  backend.setBrowserFilePicker(createFileBrowser($<HTMLDialogElement>('#file-browser')));
}

// ---- Views: playback and settings ----

const logView = backend.isDesktop ? createLogView($('#log-setting')) : null;

/** Scroll position of the timeline while it is hidden behind the settings. */
let hiddenScrollLeft = 0;

/**
 * Switches between playback and settings. The timeline is only hidden, never
 * rebuilt, and polling goes on, so playback is exactly where it was on return.
 */
function showView(next: typeof shownView): void {
  if (next === shownView) return;
  const focused = document.activeElement;
  if (next === 'settings') {
    endClipDrag(false);
    endScrub(false);
    hiddenScrollLeft = scroller.scrollLeft;
  }
  shownView = next;
  playbackView.hidden = next !== 'playback';
  settingsView.hidden = next !== 'settings';
  logView?.setVisible(next === 'settings');
  settingsBack.hidden = next !== 'settings';
  showTransport();
  // Nothing is opened from the settings.
  openMenu.open = false;
  sourcePanel.hidden = next !== 'playback';
  setAttr(settingsToggle, 'aria-pressed', String(next === 'settings'));
  if (next === 'playback') {
    render();
    // A hidden element may lose its scroll position.
    scrollTimelineTo(hiddenScrollLeft);
    renderTicks();
    // What had the focus is hidden now; keep it on the control that brings the settings back.
    if (focused === settingsBack || settingsView.contains(focused)) settingsToggle.focus();
  } else {
    window.scrollTo(0, 0);
  }
}

settingsToggle.addEventListener('click', () => showView(shownView === 'settings' ? 'playback' : 'settings'));
settingsBack.addEventListener('click', () => showView('playback'));

// What a setting does is told only when asked: its "i" folds the description out and in.
for (const button of document.querySelectorAll<HTMLButtonElement>('#view-settings .info, .ways-foot .info')) {
  const text = $(`#${button.getAttribute('aria-controls')}`);
  button.addEventListener('click', () => {
    text.hidden = !text.hidden;
    button.setAttribute('aria-expanded', String(!text.hidden));
  });
}

// ---- Transport ----

function togglePlay(): void {
  if (!state || playButton.disabled) return;
  void run(state.playing ? backend.pause : backend.play);
}

playButton.addEventListener('click', togglePlay);
stopButton.addEventListener('click', () => void run(backend.stop));

/** How far the two buttons beside play jump. */
const SKIP_S = 10;
skipBackButton.addEventListener('click', () => void run(() => backend.skip(-SKIP_S)));
skipAheadButton.addEventListener('click', () => void run(() => backend.skip(SKIP_S)));

const sendGeneralVolume = throttle((value: number) => void run(() => backend.setGeneralVolume(value)), VOLUME_SEND_MS);
generalVolume.addEventListener('input', () => {
  setText(generalVolumeOut, `${generalVolume.valueAsNumber} %`);
  showShare(generalVolume);
  sendGeneralVolume(generalVolume.valueAsNumber);
});

positionInput.addEventListener('input', () => {
  // Preview the target time while dragging; the seek itself waits for `change`.
  if (!state) return;
  showShare(positionInput);
  setText(timeText, timeReadout(positionInput.valueAsNumber, totalDuration(state), state.live));
  placePlayhead(state);
});
positionInput.addEventListener('change', () => {
  const seconds = positionInput.valueAsNumber;
  if (Number.isFinite(seconds)) void run(() => backend.seek(seconds));
});

document.addEventListener(
  'keydown',
  (event) => {
    // Escape gives up a drag in progress: the clip, or the seek on the ruler.
    if (event.key !== 'Escape' || (!clipDrag && scrub?.pointerId == null)) return;
    event.preventDefault();
    event.stopPropagation();
    endClipDrag(false);
    endScrub(false);
  },
  { capture: true },
);

// Escape leaves the settings. An open dialog takes the key for itself.
document.addEventListener('keydown', (event) => {
  if (event.key !== 'Escape' || shownView !== 'settings' || document.querySelector('dialog[open]')) return;
  event.preventDefault();
  showView('playback');
});

document.addEventListener('keydown', (event) => {
  if (event.code !== 'Space' || event.repeat || event.ctrlKey || event.metaKey || event.altKey) return;
  const target = event.target;
  if (target instanceof Element && target.closest('input, select, button, textarea, summary, dialog')) return;
  event.preventDefault();
  togglePlay();
});

// ---- Start ----

// In the language of last time, until the app says which one it is set to.
const startLanguage = rememberedLanguage();
if (startLanguage !== null && startLanguage !== getLanguage()) applyLanguage(startLanguage);

// A row from the start, so the page does not jump when the first state arrives.
syncSlotViews(MIN_OUTPUTS);
requestAnimationFrame(animate);
void refreshDevices();
void poll();
