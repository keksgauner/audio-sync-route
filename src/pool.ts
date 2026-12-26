// The pool: every file and address once, with its audio tracks. An entry or
// one of its tracks is dragged onto an output.

import type { AudioTrack, PoolItem, SlotState } from './types.ts';
import { formatTime, trackLabel } from './format.ts';
import { gainLabel } from './gain.ts';
import { t } from './i18n.ts';
import { messageLine } from './protected.ts';

/** An entry of the pool, and which of its tracks; null leaves the choice to the app. */
export interface PoolPick {
  item: number;
  track: number | null;
}

/** Where a pick can be dropped: an output, `new` for one more, or a place in the queue. */
export type DropTarget = number | 'new' | { queueAt: number };

/** The place in the queue for what is dropped at height `y`: before the first entry whose middle is below. */
export function queuePlace(y: number, boxes: readonly { top: number; bottom: number }[]): number {
  const place = boxes.findIndex((box) => y < (box.top + box.bottom) / 2);
  return place === -1 ? boxes.length : place;
}

export interface PoolChoice {
  value: string;
  label: string;
}

/** Outputs that play a track, or with `track` null any track of the entry. */
export function outputsPlaying(slots: readonly SlotState[], path: string, track: number | null): number[] {
  return slots.flatMap((slot, index) => (slot.path === path && (track === null || slot.track === track) ? [index] : []));
}

/** The tracks to choose from under "More": each of every entry that is ready. */
export function poolChoices(items: readonly PoolItem[], label: (track: AudioTrack, index: number) => string): PoolChoice[] {
  return items
    .filter((item) => item.status === 'ready')
    .flatMap((item) => item.tracks.map((track, index) => ({ value: `${item.id}:${track.id}`, label: `${item.fileName} · ${label(track, index)}` })));
}

/**
 * The entries in which every word of `text` occurs: in the name, the file's
 * place or address, or a track. Upper and lower case count the same.
 */
export function poolMatches(items: readonly PoolItem[], text: string): PoolItem[] {
  const words = text.toLowerCase().split(/\s+/).filter((word) => word !== '');
  return items.filter((item) => {
    const all = [item.fileName, item.path, ...item.tracks.map(trackLabel)].join('\n').toLowerCase();
    return words.every((word) => all.includes(word));
  });
}

/** The length of an entry, or from where to where it plays if it is cut. */
export function playedRange(item: PoolItem): string {
  const whole = formatTime(item.duration ?? 0);
  if (item.clipStart === null && item.clipEnd === null) return whole;
  return `${formatTime(item.clipStart ?? 0)}–${item.clipEnd === null ? whole : formatTime(item.clipEnd)}`;
}

/** The choice that stands for what an output plays, or an empty text. */
export function currentChoice(items: readonly PoolItem[], slot: SlotState): string {
  const item = items.find((entry) => entry.path === slot.path && entry.status === 'ready');
  return item === undefined || slot.track === null ? '' : `${item.id}:${slot.track}`;
}

export function parseChoice(value: string): PoolPick | null {
  const parts = /^(\d+):(\d+)$/.exec(value);
  return parts === null ? null : { item: Number(parts[1]), track: Number(parts[2]) };
}

/** A press becomes a drag once the pointer moved this many pixels. */
const DRAG_THRESHOLD_PX = 5;
/** This close to the edge of the window the page scrolls along during a drag. */
const SCROLL_EDGE_PX = 70;
const SCROLL_STEP_PX = 12;

export interface PoolActions {
  /** Opens a copy-protected page in the browser. */
  openProtected(address: string): void;
  remove(item: number): void;
  /** Opens the window in which the entry is cut. */
  cut(item: PoolItem): void;
  /** Opens the window in which the entry is made louder or quieter. */
  adjust(item: PoolItem): void;
  /** Opens the window that tells what is known of the entry. */
  tell(item: PoolItem): void;
  /** Tries an entry again that failed or broke off. */
  retry(item: PoolItem): void;
  /** Puts the entry at the end of the queue. */
  queue(item: number): void;
  drop(pick: PoolPick, target: DropTarget): void;
  /** What lies at this point of the window. */
  targetAt(x: number, y: number, pick: PoolPick): DropTarget | null;
  /** Shows where the pick would go. */
  mark(target: DropTarget | null): void;
  /** Bottom of the part of the window that is not covered. */
  bottom(): number;
}

export interface PoolView {
  render(items: readonly PoolItem[], slots: readonly SlotState[], language: string): void;
}

/** `bin` holds the icon of the button that removes an entry. */
export function createPool(list: HTMLUListElement, bin: HTMLTemplateElement, actions: PoolActions): PoolView {
  let signature = '';
  let drag: { pick: PoolPick; label: string; source: HTMLElement; pointerId: number; startX: number; startY: number; x: number; y: number; ghost: HTMLElement | null } | null = null;

  function endDrag(commit: boolean): void {
    if (drag === null) return;
    const { pick, ghost, x, y, source } = drag;
    drag = null;
    source.classList.remove('dragging');
    actions.mark(null);
    if (ghost === null) return;
    ghost.remove();
    const target = commit ? actions.targetAt(x, y, pick) : null;
    if (target !== null) actions.drop(pick, target);
  }

  function follow(): void {
    if (drag === null || drag.ghost === null) return;
    drag.ghost.style.transform = `translate(${drag.x + 12}px, ${drag.y + 8}px)`;
    if (drag.y > actions.bottom() - SCROLL_EDGE_PX) window.scrollBy(0, SCROLL_STEP_PX);
    else if (drag.y < SCROLL_EDGE_PX) window.scrollBy(0, -SCROLL_STEP_PX);
    actions.mark(actions.targetAt(drag.x, drag.y, drag.pick));
    requestAnimationFrame(follow);
  }

  function makeDraggable(el: HTMLElement, pick: PoolPick, label: string): void {
    el.classList.add('draggable');
    el.title = t('poolDragHint');
    el.addEventListener('pointerdown', (event) => {
      if (event.button !== 0 || drag !== null) return;
      event.preventDefault();
      el.setPointerCapture(event.pointerId);
      drag = { pick, label, source: el, pointerId: event.pointerId, startX: event.clientX, startY: event.clientY, x: event.clientX, y: event.clientY, ghost: null };
    });
    el.addEventListener('pointermove', (event) => {
      if (drag?.pointerId !== event.pointerId) return;
      drag.x = event.clientX;
      drag.y = event.clientY;
      if (drag.ghost !== null || Math.hypot(drag.x - drag.startX, drag.y - drag.startY) < DRAG_THRESHOLD_PX) return;
      const ghost = document.createElement('div');
      ghost.className = 'pool-ghost';
      ghost.textContent = drag.label;
      document.body.append(ghost);
      drag.ghost = ghost;
      el.classList.add('dragging');
      follow();
    });
    el.addEventListener('pointerup', (event) => {
      if (drag?.pointerId === event.pointerId) endDrag(true);
    });
    el.addEventListener('pointercancel', (event) => {
      if (drag?.pointerId === event.pointerId) endDrag(false);
    });
  }

  document.addEventListener(
    'keydown',
    (event) => {
      if (event.key !== 'Escape' || drag === null) return;
      event.preventDefault();
      event.stopPropagation();
      endDrag(false);
    },
    { capture: true },
  );

  /** Entries whose error is shown whole. */
  const opened = new Set<number>();
  /** What tells of each entry how far it is fetched; it changes too often to build the entries anew. */
  const lines = new Map<number, { percent: HTMLElement; line: HTMLElement }>();

  function showFetched(item: PoolItem): void {
    const shown = lines.get(item.id);
    if (shown === undefined) return;
    const { percent, line } = shown;
    const { fetched } = item;
    line.hidden = fetched === null;
    percent.hidden = fetched === null || fetched >= 100;
    if (fetched === null) return;
    const value = String(fetched);
    if (line.getAttribute('aria-valuenow') === value) return;
    line.setAttribute('aria-valuenow', value);
    line.style.setProperty('--fetched', `${value}%`);
    line.classList.toggle('whole', fetched >= 100);
    const text = fetched >= 100 ? t('poolFetched') : t('poolFetching', { percent: fetched });
    line.title = text;
    percent.title = text;
    percent.textContent = `${value} %`;
  }

  function badges(outputs: number[]): HTMLElement[] {
    return outputs.map((index) => {
      const badge = document.createElement('span');
      badge.className = `badge n${index + 1}`;
      badge.textContent = String(index + 1);
      badge.title = t('output', { number: index + 1 });
      return badge;
    });
  }

  function span(className: string, text: string): HTMLSpanElement {
    const el = document.createElement('span');
    el.className = className;
    el.textContent = text;
    return el;
  }

  function button(className: string, text: string, title: string, label: string, click: () => void): HTMLButtonElement {
    const el = document.createElement('button');
    el.type = 'button';
    el.className = className;
    el.textContent = text;
    el.title = title;
    el.setAttribute('aria-label', label);
    el.addEventListener('click', click);
    return el;
  }

  /** The bar below an entry: bin and "i" at the left, cutting in the middle, "+" at the right. */
  function buttons(item: PoolItem, used: boolean, finite: boolean): HTMLDivElement {
    const name = item.fileName;
    const removeTitle = t(item.uploaded ? 'poolRemoveUploaded' : used ? 'poolRemoveUsed' : 'poolRemove');
    const remove = button('pool-button pool-delete', '', removeTitle, t('poolRemoveName', { name }), () => actions.remove(item.id));
    remove.append(bin.content.cloneNode(true));
    remove.classList.toggle('used', used);
    const info = button('info', 'i', t('poolInfo'), t('poolInfoName', { name }), () => actions.tell(item));
    info.setAttribute('aria-haspopup', 'dialog');

    const left = span('pool-side', '');
    const middle = span('pool-side', '');
    const right = span('pool-side', '');
    // A sent file that cannot be played does not get better by another try.
    if (item.error !== null && !item.uploaded) {
      middle.append(button('pool-button pool-retry', '↻', t('poolRetry'), t('poolRetryName', { name }), () => actions.retry(item)));
    }
    if (finite && item.error === null) {
      const cut = button('pool-button pool-cut', '✂', t('clipTitle'), t('clipName', { name }), () => actions.cut(item));
      cut.setAttribute('aria-haspopup', 'dialog');
      cut.classList.toggle('used', item.clipStart !== null || item.clipEnd !== null);
      middle.append(cut);
    }
    if (item.status === 'ready' && item.error === null) {
      const gain = button('pool-button pool-gain', item.gain === 0 ? 'dB' : gainLabel(item.gain), t('gainTitle'), t('gainName', { name }), () => actions.adjust(item));
      gain.setAttribute('aria-haspopup', 'dialog');
      gain.classList.toggle('used', item.gain !== 0);
      middle.append(gain);
    }
    if (item.error === null) {
      // What has no end never lets the next one have its turn.
      const endless = item.status === 'ready' && !finite;
      const queue = button('pool-button', '+', t(endless ? 'queueNoEnd' : 'queueAdd'), t('queueAddName', { name }), () => actions.queue(item.id));
      queue.disabled = endless;
      left.append(remove, info);
      right.append(queue);
    } else {
      // What failed is mostly to go: the bin takes the place of "+".
      left.append(info);
      right.append(remove);
    }
    const bar = document.createElement('div');
    bar.className = 'pool-buttons';
    bar.append(left, middle, right);
    return bar;
  }

  function row(item: PoolItem, slots: readonly SlotState[]): HTMLLIElement {
    const li = document.createElement('li');
    li.className = `pool-item ${item.error === null ? item.status : 'failed'}`;
    const head = document.createElement('div');
    head.className = 'pool-head';
    const name = span('pool-name', item.fileName);
    name.title = item.path;
    if (item.status === 'loading') {
      const spinner = span('spinner', '');
      spinner.setAttribute('aria-hidden', 'true');
      head.append(spinner);
    }
    if (item.status === 'ready') {
      // The whole entry is taken by its grip, so that a finger can still scroll on the name.
      const grip = span('pool-grip', '⠿');
      makeDraggable(grip, { item: item.id, track: null }, item.fileName);
      head.append(grip);
    }
    head.append(name);
    const percent = span('pool-percent', '');
    head.append(percent);
    if (item.isStream) head.append(span('tag', 'Stream'));
    if (item.live) head.append(span('tag live', 'Live'));
    const finite = item.duration !== null && item.duration > 0;
    if (finite) head.append(span('pool-time', playedRange(item)));
    li.append(head);
    if (item.error !== null) {
      const line = messageLine('span', `error-text${opened.has(item.id) ? ' open' : ''}`, item.error, actions.openProtected);
      line.title = item.error;
      line.addEventListener('click', () => {
        if (line.classList.toggle('open')) opened.add(item.id);
        else opened.delete(item.id);
      });
      li.append(line);
    }
    if (item.tracks.length > 0) {
      const tracks = document.createElement('div');
      tracks.className = 'pool-tracks';
      item.tracks.forEach((track, index) => {
        const label = trackLabel(track, index);
        const chip = span('pool-track', label);
        chip.append(...badges(outputsPlaying(slots, item.path, track.id)));
        makeDraggable(chip, { item: item.id, track: track.id }, `${item.fileName} · ${label}`);
        tracks.append(chip);
      });
      li.append(tracks);
    }
    li.append(buttons(item, outputsPlaying(slots, item.path, null).length > 0, finite));
    const line = document.createElement('div');
    line.className = 'pool-fetched';
    line.setAttribute('role', 'progressbar');
    line.setAttribute('aria-label', item.fileName);
    li.append(line);
    lines.set(item.id, { percent, line });
    return li;
  }

  return {
    render(items, slots, language) {
      // What is being dragged must stay; the next state brings the rest.
      if (drag !== null) return;
      const next = JSON.stringify([language, items.map((item) => ({ ...item, fetched: item.fetched !== null })), slots.map((slot) => [slot.path, slot.track])]);
      if (next !== signature) {
        signature = next;
        lines.clear();
        list.replaceChildren(...items.map((item) => row(item, slots)));
      }
      items.forEach(showFetched);
    },
  };
}
