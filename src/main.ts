// Control panel. It holds no audio state of its own: it shows what the backend
// reports and sends every change to the backend.

import { addressChoices, parsePort, reachHint } from './remote.ts';
import * as backend from './backend.ts';
import type { SlotIndex } from './backend.ts';
import { createFileBrowser } from './file-browser.ts';
import {
  deviceOptions,
  foldedSummary,
  formatMs,
  formatTime,
  knownDeviceNames,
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
import type { OutputDevice, PlayerState, RemoteInfo, SlotState } from './types.ts';

const POLL_MS = 250;
/** Polling interval while the page is not visible. */
const POLL_HIDDEN_MS = 1000;
/** Volume changes are sent at most this often while the slider moves. */
const VOLUME_SEND_MS = 100;
/** A slider counts as "in use" for this long after its last input event. */
const SLIDER_SETTLE_MS = 600;
const NO_SOURCE = 'Keine Quelle geladen';
const CLOCK_HINT = 'Gibt den Takt vor. Die anderen Ausgaben richten sich nach ihr.';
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
/** Error of the last user action; stays until the next action succeeds. */
let actionError: string | null = null;
/** Note about the sources opened last (some were left out); stays until the next opening. */
let sourceNotice: string | null = null;
/** A dialog that asks for files or addresses is open. */
let picking = false;
/** What is being loaded right now, as shown to the user; null while nothing is. */
let progress: string | null = null;
/** An output is being added or removed right now. */
let changingSlots = false;
/** Commands that were sent but not answered yet. */
let pendingCommands = 0;
/** Counts commands, so a poll that overlapped with one can be recognised. */
let commandEpoch = 0;

function setState(next: PlayerState): void {
  state = next;
  stateAt = performance.now();
}

/** Sources cannot be opened, changed or removed while something of the kind is going on. */
function sourcesBusy(): boolean {
  return picking || progress !== null || changingSlots;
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
const settingsToggle = $<HTMLButtonElement>('#settings-toggle');
const settingsBack = $<HTMLButtonElement>('#settings-back');
const playbackView = $('#view-playback');
const settingsView = $('#view-settings');
const sourcePanel = $('#source-panel');
const openMenu = $<HTMLDetailsElement>('#open-menu');
const openSummary = $('#open-summary');
const pictureBox = $('#picture');
const picturePanel = $('#picture-panel');
const pictureNote = $('#picture-note');
const pictureSetting = $('#picture-setting');
const showVideoInput = $<HTMLInputElement>('#show-video');
const transportBar = $('.transport');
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
const deviceList = $<HTMLUListElement>('#device-list');
const deviceListEmpty = $('#device-list-empty');
const refreshDevicesButton = $<HTMLButtonElement>('#refresh-devices');
const remotePanel = $('#remote-panel');
const remoteNote = $('#remote-note');
const remoteInput = $<HTMLInputElement>('#remote-enabled');
const remoteDetails = $('#remote-details');
const remoteAddress = $<HTMLSelectElement>('#remote-address');
const remotePort = $<HTMLInputElement>('#remote-port');
const remoteReach = $('#remote-reach');
const remoteUrls = $<HTMLUListElement>('#remote-urls');
const remoteError = $('#remote-error');
const playButton = $<HTMLButtonElement>('#play');
const stopButton = $<HTMLButtonElement>('#stop');
const positionInput = $<HTMLInputElement>('#position');
const timeText = $('#time');
const liveTag = $('#live-tag');

const streamDialog = createStreamDialog($<HTMLDialogElement>('#stream-dialog'));

const positionInUse = trackSliderUse(positionInput);

// ---- Talking to the backend ----

function reportError(error: unknown): void {
  if (error instanceof backend.ConnectionError) connectionLost = true;
  else actionError = errorMessage(error);
}

/**
 * Sends a command, shows the state it returns. Resolves to false if it failed.
 *
 * `slow` is for commands that open a source: a stream can take half a minute.
 * Polling then goes on as usual, so the position keeps moving and the other
 * controls keep working; only a poll that overlaps with the answer is dropped.
 */
async function run(command: () => Promise<PlayerState>, slow = false): Promise<boolean> {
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
    return true;
  } catch (error) {
    reportError(error);
    return false;
  } finally {
    if (!slow) pendingCommands--;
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
    if (fresh) setState(next);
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

function load(slot: SlotIndex, source: string): Promise<boolean> {
  return run(() => backend.loadFile(slot, source), true);
}

/** Loads one source (a file path or a stream address) into one output. */
async function loadInto(slot: SlotIndex, source: string | null): Promise<void> {
  if (source === null || sourcesBusy()) return;
  progress = `Lade Ausgabe ${slot + 1} …`;
  render();
  try {
    await load(slot, source);
  } finally {
    progress = null;
    render();
  }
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
  progress = 'Bereite Ausgaben vor …';
  render();
  try {
    const plan = planOutputs(state.slots.length, sources.length);
    for (const index of plan.remove) {
      if (!(await run(() => backend.removeSlot(index)))) return;
    }
    for (let added = 0; added < plan.add; added++) {
      if (!(await run(() => backend.addSlot(true), true))) return;
    }
    // The backend knows how many outputs there are now.
    const steps = planLoads(state?.slots.length ?? MIN_OUTPUTS, sources);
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

// ---- Timeline geometry ----

/** Scale the user chose, in pixels per second; null shows everything ("Alles"). */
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
/** File of output 1 the zoom belongs to; a new file shows everything again. */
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
  if (current.playing) position += Math.min((performance.now() - stateAt) / 1000, MAX_EXTRAPOLATION_S);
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

  const masterPath = current.slots[0]?.path ?? null;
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
  if (event.button !== 0 || !state || state.slots[0]?.path == null || scrub?.pointerId != null) return;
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
  fileName: HTMLElement;
  streamTag: HTMLElement;
  chooseFileButton: HTMLButtonElement;
  chooseStreamButton: HTMLButtonElement;
  /** Not on the first output: it carries the playback and cannot be emptied. */
  clearFileButton: HTMLButtonElement | null;
  /** Not on the first output. */
  removeSlotButton: HTMLButtonElement | null;
  /** Not on the first output: it sets the clock and stays first. */
  moveSlotButton: HTMLButtonElement | null;
  volume: HTMLInputElement;
  volumeOut: HTMLOutputElement;
  muteButton: HTMLButtonElement;
  volumeInUse: () => boolean;
  /** Reminder, next to "Mehr", of a folded-away volume that is not at its default. */
  moreNote: HTMLElement;
  /** Not on the first output: it sets the clock, the others are placed against it. */
  startInput: HTMLInputElement | null;
  startButtons: HTMLButtonElement[];
  driftText: HTMLElement | null;
  clip: HTMLElement;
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
    await backend.testDevice(device, view.index);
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

/** The row at this height of the window, among the outputs that can move. */
function rowAt(y: number): SlotIndex {
  let row = 1;
  for (const view of slotViews.slice(1)) {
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

/** Puts an output at another place. Output 1 stays where it is. */
function moveOutput(from: SlotIndex, to: SlotIndex): void {
  if (from === to || to < 1 || to >= slotViews.length) return;
  void changeSlots(() => backend.moveSlot(from, to)).then((moved) => {
    if (!moved) return;
    // Other outputs sit in these rows now, so the test results shown there are theirs no more.
    for (const view of slotViews.slice(Math.min(from, to), Math.max(from, to) + 1)) clearTestStatus(view);
    slotViews[to]?.moveSlotButton?.focus();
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
    if (event.ctrlKey || event.metaKey || event.altKey || clipDrag) return;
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
  const first = index === 0;
  const id = (part: string): string => `slot${index}-${part}`;

  // Row 1 of the grid is the ruler.
  for (const cell of [header, lane]) {
    cell.style.setProperty('--row', String(index + 2));
    cell.classList.add(`n${number}`);
  }

  $('.badge', header).textContent = String(number);
  const title = $('.slot-title', header);
  title.textContent = `Ausgabe ${number}`;
  title.id = id('title');
  header.setAttribute('aria-labelledby', title.id);

  const bind = (labelSelector: string, control: HTMLElement, part: string): void => {
    control.id = id(part);
    $<HTMLLabelElement>(labelSelector, header).htmlFor = control.id;
  };
  const trackSelect = $<HTMLSelectElement>('.track-select', header);
  const deviceSelect = $<HTMLSelectElement>('.device-select', header);
  const volume = $<HTMLInputElement>('.volume', header);
  const testButton = $<HTMLButtonElement>('.test', header);
  const chooseFileButton = $<HTMLButtonElement>('.choose-file', header);
  const chooseStreamButton = $<HTMLButtonElement>('.choose-stream', header);
  const muteButton = $<HTMLButtonElement>('.mute', header);
  const clip = $('.clip', lane);
  trackSelect.id = id('track');
  deviceSelect.id = id('device');
  clip.id = id('clip');
  bind('.volume-label', volume, 'volume');
  const volumeOut = $<HTMLOutputElement>('.volume-out', header);
  volumeOut.htmlFor.add(volume.id);

  let clearFileButton: HTMLButtonElement | null = $<HTMLButtonElement>('.clear-file', header);
  let removeSlotButton: HTMLButtonElement | null = $<HTMLButtonElement>('.remove-slot', header);
  let startInput: HTMLInputElement | null = $<HTMLInputElement>('.start-input', header);
  let driftText: HTMLElement | null = $('.drift', header);
  let startButtons = [...header.querySelectorAll<HTMLButtonElement>('.th-start button')];
  let moveSlotButton: HTMLButtonElement | null = $<HTMLButtonElement>('.move-slot', header);
  if (first) {
    clearFileButton.remove();
    // Output 1 can be neither removed nor moved; its part of the bar is empty.
    removeSlotButton.remove();
    moveSlotButton.remove();
    removeSlotButton = moveSlotButton = null;
    $('.th-start', header).remove();
    driftText.remove();
    clearFileButton = startInput = driftText = null;
    startButtons = [];
    // Output 1 sets the clock: its clip cannot be moved.
    clip.classList.add('locked');
    clip.setAttribute('role', 'img');
    clip.setAttribute('aria-label', 'Ausgabe 1, gibt den Takt vor');
    clip.title = CLOCK_HINT;
  } else {
    $('.clock-note', header).remove();
    $('.clip-lock', clip).remove();
    bind('.start-label', startInput, 'start');
    clip.tabIndex = 0;
    clip.setAttribute('role', 'slider');
    clip.setAttribute('aria-orientation', 'horizontal');
    clip.title = 'Ziehen, um den Start zu verschieben. Pfeiltasten: 10 ms, mit Umschalt 100 ms.';
  }

  const view: SlotView = {
    index,
    header,
    lane,
    trackSelect,
    deviceSelect,
    testButton,
    testStatus: $('.test-status', header),
    fileName: $('.slot-file', header),
    streamTag: $('.slot-stream', header),
    chooseFileButton,
    chooseStreamButton,
    clearFileButton,
    removeSlotButton,
    moveSlotButton,
    volume,
    volumeOut,
    muteButton,
    volumeInUse: trackSliderUse(volume),
    moreNote: $('.more-note', header),
    startInput,
    startButtons,
    driftText,
    clip,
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
  chooseFileButton.addEventListener('click', () => {
    void ask(backend.pickFile).then((path) => loadInto(index, path));
  });
  chooseStreamButton.addEventListener('click', () => {
    const slot = state?.slots[index];
    const current = slot?.isStream ? (slot.path ?? '') : '';
    void ask(() => streamDialog.askOne(`Stream-Adresse für Ausgabe ${number}`, current)).then((address) => loadInto(index, address));
  });
  clearFileButton?.addEventListener('click', () => void run(() => backend.clearSlot(index)));

  if (moveSlotButton) {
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

  removeSlotButton?.addEventListener('click', () => {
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

  if (startInput) {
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

let bannerSignature = '';

function renderBanner(): void {
  const candidates = [
    connectionLost ? new backend.ConnectionError().message : null,
    actionError,
    sourceNotice,
    state?.notice ?? null,
  ];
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

/** Name of what an output plays. The backend names files and streams alike. */
function sourceLabel(slot: SlotState | undefined): string {
  if (!slot || slot.path === null) return NO_SOURCE;
  return slot.fileName ?? 'Quelle ohne Namen';
}

function renderSlot(view: SlotView, slot: SlotState, current: PlayerState, force: boolean): void {
  if (slot.tracks.length === 0) {
    const label = slot.path === null ? NO_SOURCE : 'Keine Tonspur gefunden';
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

  const busy = sourcesBusy();
  setText(view.fileName, sourceLabel(slot));
  view.fileName.title = slot.path ?? '';
  view.streamTag.hidden = !(slot.path !== null && slot.isStream);
  view.chooseFileButton.disabled = busy;
  view.chooseStreamButton.disabled = busy;
  if (view.clearFileButton) view.clearFileButton.disabled = slot.path === null || busy;
  if (view.removeSlotButton) {
    // The backend keeps at least two outputs.
    view.removeSlotButton.hidden = current.slots.length <= MIN_OUTPUTS;
    view.removeSlotButton.disabled = busy;
  }
  if (view.moveSlotButton) {
    // Output 1 stays first, so it takes three outputs to have a choice.
    view.moveSlotButton.hidden = current.slots.length <= MIN_OUTPUTS;
    view.moveSlotButton.disabled = busy;
  }

  const volume = Math.round(slot.volume);
  if (!view.volumeInUse() && view.volume.valueAsNumber !== volume) view.volume.value = String(volume);
  setText(view.volumeOut, `${view.volumeInUse() ? view.volume.valueAsNumber : volume} %`);
  view.volume.disabled = false;
  setAttr(view.muteButton, 'aria-pressed', String(slot.muted));
  view.muteButton.disabled = false;
  setText(view.moreNote, foldedSummary(slot.volume));

  if (view.startInput && (force || document.activeElement !== view.startInput)) {
    const value = startInputValue(shownStartMs(view, slot));
    if (view.startInput.value !== value) view.startInput.value = value;
  }
  if (view.driftText) {
    setText(view.driftText, `Aktuelle Abweichung: ${slot.driftMs === null ? '–' : formatMs(slot.driftMs)}`);
  }
}

/** The clip of one output: where it sits on the lane and what it says. */
function renderClip(view: SlotView, slot: SlotState, current: PlayerState, limitMs: number): void {
  const loaded = slot.path !== null;
  view.clip.hidden = !loaded;
  view.laneEmpty.hidden = loaded;
  if (!loaded) return;

  const startMs = shownStartMs(view, slot);
  const box = clipBox({ start: msToSeconds(startMs), duration: slot.duration ?? totalDuration(current) }, layout());
  setStyle(view.clip, 'left', `${box.left.toFixed(2)}px`);
  // Never thinner than a handle one can still grab.
  setStyle(view.clip, 'width', `${Math.max(box.width, 6).toFixed(2)}px`);

  setText(view.clipName, sourceLabel(slot));
  view.clipStream.toggleAttribute('hidden', !slot.isStream);
  const trackIndex = slot.tracks.findIndex((track) => track.id === slot.track);
  const parts = [trackIndex >= 0 ? trackLabel(slot.tracks[trackIndex], trackIndex) : null];
  if (view.index > 0 && startMs !== 0) parts.push(`Start ${formatStart(startMs)}`);
  setText(view.clipMeta, parts.filter((part): part is string => part !== null).join(' · '));

  if (view.index > 0) {
    setAttr(view.clip, 'aria-label', `Ausgabe ${view.index + 1}, Start ${formatStart(startMs)}`);
    setAttr(view.clip, 'aria-valuemin', String(-limitMs));
    setAttr(view.clip, 'aria-valuemax', String(limitMs));
    setAttr(view.clip, 'aria-valuenow', String(startMs));
    setAttr(view.clip, 'aria-valuetext', formatStart(startMs));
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
  const spoken = current.live ? `${formatTime(shown)}, live` : `${formatTime(shown)} von ${formatTime(duration)}`;
  setAttr(positionInput, 'aria-valuetext', spoken);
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
        address.title = 'Im Browser öffnen';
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

let deviceListSignature: string | null = null;

/** The list of known devices in the settings. */
function renderDeviceList(): void {
  const names = knownDeviceNames(devices);
  const signature = names.join('\n');
  if (signature === deviceListSignature) return;
  deviceListSignature = signature;
  deviceList.replaceChildren(
    ...names.map((name) => {
      const item = document.createElement('li');
      item.textContent = name;
      return item;
    }),
  );
  deviceList.hidden = names.length === 0;
  deviceListEmpty.hidden = names.length > 0;
}

/** The three ways to open something, and what is loaded. */
function renderSource(current: PlayerState | null): void {
  const busy = sourcesBusy();
  for (const button of [openFilmButton, openFilesButton, openStreamButton]) button.disabled = current === null || busy;
  setAttr(openSummary, 'aria-disabled', String(current === null || busy));
  if (busy) openMenu.open = false;
  // The picture takes its place above the outputs as soon as there is one.
  // The box for the picture is there from the start, not only once a film is loaded.
  picturePanel.hidden = !(pictureEmbedded && current !== null && current.showVideo);
  const master = current?.slots[0];
  setText(
    pictureNote,
    master?.hasVideo === true ? '' : master?.path == null ? 'Hier erscheint das Bild des Films.' : 'Diese Quelle hat kein Bild.',
  );
  showVideoInput.disabled = current === null;
  if (current !== null && !showVideoPending) showVideoInput.checked = current.showVideo;
  sourceBusy.hidden = progress === null;
  setAttr(sourcePanel, 'aria-busy', String(progress !== null));
  if (current === null) return;

  const first = current.slots[0];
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
  renderDeviceList();
  const current = state;
  renderSource(current);
  if (current === null) return;

  syncSlotViews(current.slots.length);
  current.slots.forEach((slot, index) => renderSlot(slotViews[index], slot, current, force));

  addSlotButton.hidden = current.slots.length >= MAX_OUTPUTS;
  addSlotButton.disabled = sourcesBusy();

  // Hidden lanes have no width to measure; they are laid out when they show again.
  if (shownView === 'playback') renderTimeline(current);
  renderTransport(current);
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
document.addEventListener('click', (event) => {
  if (openMenu.open && event.target instanceof Node && !openMenu.contains(event.target)) openMenu.open = false;
});
openMenu.addEventListener('keydown', (event) => {
  if (event.key === 'Escape' && openMenu.open) {
    openMenu.open = false;
    openSummary.focus();
    event.stopPropagation();
  }
});

// ---- Picture ----

/** A change of the picture setting is on its way; polls must not flip the box back meanwhile. */
let showVideoPending = false;
showVideoInput.addEventListener('change', () => {
  const show = showVideoInput.checked;
  showVideoPending = true;
  void run(() => backend.setShowVideo(show)).finally(() => {
    showVideoPending = false;
    render();
  });
});

/** Set once the app says it can draw the picture into its own window. */
let pictureEmbedded = false;
let reportedPicture = '';
/** Less than this many pixels of the picture in view are not worth showing. */
const PICTURE_MIN_VISIBLE = 48;

/**
 * The picture is not part of the page: the app lays a window of its own over
 * the box that keeps its place. That window covers everything, so it must go
 * while a menu or dialog is open, and must not reach under the transport bar.
 */
function pictureRect(): backend.PictureRect {
  const none = { x: 0, y: 0, width: 0, height: 0, clipTop: 0, clipBottom: 0 };
  if (picturePanel.hidden || shownView !== 'playback' || openMenu.open) return none;
  // Without a picture the box shows its note; the picture window would only cover it in black.
  if (state?.slots[0]?.hasVideo !== true) return none;
  if (document.querySelector('dialog[open]') !== null) return none;
  const box = pictureBox.getBoundingClientRect();
  // Scrolled partly out of view, the picture is cut off, not squeezed.
  const lowest = Math.min(transportBar.getBoundingClientRect().top - 6, window.innerHeight);
  const clipTop = Math.max(0, Math.round(-box.top));
  const clipBottom = Math.max(0, Math.round(box.bottom - lowest));
  if (box.height - clipTop - clipBottom < PICTURE_MIN_VISIBLE || box.width < PICTURE_MIN_VISIBLE) return none;
  return {
    x: Math.round(box.left),
    y: Math.round(box.top),
    width: Math.round(box.width),
    height: Math.round(box.height),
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

// Way 1: one film, every output plays one of its audio tracks.
openFilmButton.addEventListener('click', () => {
  void ask(backend.pickFile).then((path) => openSources(path === null ? null : [path]));
});

// Way 2: several audio files, one per output, in the order of their names.
openFilesButton.addEventListener('click', () => {
  void ask(backend.pickFiles).then((paths) => openSources(paths === null ? null : sortByFileName(paths)));
});

// Way 3: stream addresses, one for all outputs or one per output, in the order entered.
openStreamButton.addEventListener('click', () => {
  void ask(streamDialog.askMany).then(openSources);
});

// The new output starts with the source of output 1, which may be a slow stream.
addSlotButton.addEventListener('click', () => void changeSlots(() => backend.addSlot(), true));

refreshDevicesButton.addEventListener('click', () => void refreshDevices());

// ---- Remote control (desktop only) ----

async function updateRemote(request: () => Promise<RemoteInfo>): Promise<void> {
  try {
    remote = await request();
  } catch (error) {
    // What applied before still applies; only the message is new.
    if (remote !== null) remote = { ...remote, error: errorMessage(error) };
    else remote = { enabled: false, address: '', port: 0, addresses: [], urls: [], error: errorMessage(error) };
  }
  renderRemote();
}

if (backend.isDesktop) {
  void backend.pictureEmbedded().then((embedded) => {
    pictureEmbedded = embedded;
    if (embedded) {
      render();
      requestAnimationFrame(followPicture);
    }
  });
  remotePanel.hidden = false;
  // The picture only exists on the machine the app runs on.
  pictureSetting.hidden = false;
  remoteInput.addEventListener('change', () => {
    const enabled = remoteInput.checked;
    void updateRemote(() => backend.setRemote(enabled));
  });
  const applyEndpoint = (): void => {
    const port = parsePort(remotePort.value);
    if (port === null) {
      if (remote !== null) remote = { ...remote, error: 'Der Port muss eine Zahl von 1024 bis 65535 sein.' };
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
  // The remote control cannot switch itself on or off.
  remoteNote.hidden = false;
  backend.setBrowserFilePicker(createFileBrowser($<HTMLDialogElement>('#file-browser')));
}

// ---- Views: playback and settings ----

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
  settingsBack.hidden = next !== 'settings';
  // The settings are not about playback: no transport bar there.
  transportBar.hidden = next !== 'playback';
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

// ---- Transport ----

function togglePlay(): void {
  if (!state || playButton.disabled) return;
  void run(state.playing ? backend.pause : backend.play);
}

playButton.addEventListener('click', togglePlay);
stopButton.addEventListener('click', () => void run(backend.stop));

positionInput.addEventListener('input', () => {
  // Preview the target time while dragging; the seek itself waits for `change`.
  if (!state) return;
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

// Two rows from the start, so the page does not jump when the first state arrives.
syncSlotViews(MIN_OUTPUTS);
requestAnimationFrame(animate);
void refreshDevices();
void poll();
