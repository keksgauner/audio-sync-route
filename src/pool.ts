// The pool: every file and address once, with its audio tracks. An entry or
// one of its tracks is dragged onto an output.

import type { AudioTrack, PoolItem, SlotState } from './types.ts';
import { formatTime, trackLabel } from './format.ts';
import { t } from './i18n.ts';
import { messageLine } from './protected.ts';

/** An entry of the pool, and which of its tracks; null leaves the choice to the app. */
export interface PoolPick {
  item: number;
  track: number | null;
}

/** Where a pick can be dropped: an output, or `new` for one more. */
export type DropTarget = number | 'new';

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
  /** Tries an entry again that failed or broke off. */
  retry(item: PoolItem): void;
  /** Puts the entry at the end of the queue. */
  queue(item: number): void;
  drop(pick: PoolPick, target: DropTarget): void;
  /** What lies at this point of the window. */
  targetAt(x: number, y: number): DropTarget | null;
  /** Shows where the pick would go. */
  mark(target: DropTarget | null): void;
  /** Bottom of the part of the window that is not covered. */
  bottom(): number;
}

export interface PoolView {
  render(items: readonly PoolItem[], slots: readonly SlotState[], language: string): void;
}

export function createPool(list: HTMLUListElement, actions: PoolActions): PoolView {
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
    const target = commit ? actions.targetAt(x, y) : null;
    if (target !== null) actions.drop(pick, target);
  }

  function follow(): void {
    if (drag === null || drag.ghost === null) return;
    drag.ghost.style.transform = `translate(${drag.x + 12}px, ${drag.y + 8}px)`;
    if (drag.y > actions.bottom() - SCROLL_EDGE_PX) window.scrollBy(0, SCROLL_STEP_PX);
    else if (drag.y < SCROLL_EDGE_PX) window.scrollBy(0, -SCROLL_STEP_PX);
    actions.mark(actions.targetAt(drag.x, drag.y));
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
    if (item.isStream) head.append(span('tag', 'Stream'));
    if (item.live) head.append(span('tag live', 'Live'));
    const finite = item.duration !== null && item.duration > 0;
    const isCut = item.clipStart !== null || item.clipEnd !== null;
    if (finite) {
      const whole = formatTime(item.duration ?? 0);
      head.append(span('pool-time', isCut ? `${formatTime(item.clipStart ?? 0)}–${item.clipEnd === null ? whole : formatTime(item.clipEnd)}` : whole));
      const cut = document.createElement('button');
      cut.type = 'button';
      cut.className = 'pool-queue pool-cut';
      cut.textContent = '✂';
      cut.title = t('clipTitle');
      cut.setAttribute('aria-label', t('clipName', { name: item.fileName }));
      cut.setAttribute('aria-haspopup', 'dialog');
      cut.classList.toggle('used', isCut);
      cut.addEventListener('click', () => actions.cut(item));
      head.append(cut);
    }
    if (item.error !== null) {
      const retry = document.createElement('button');
      retry.type = 'button';
      retry.className = 'pool-queue pool-retry';
      retry.textContent = '↻';
      retry.title = t('poolRetry');
      retry.setAttribute('aria-label', t('poolRetryName', { name: item.fileName }));
      retry.addEventListener('click', () => actions.retry(item));
      head.append(retry);
    }
    // What has no end never lets the next one have its turn.
    const endless = item.status === 'ready' && !(item.duration !== null && item.duration > 0);
    const queue = document.createElement('button');
    queue.type = 'button';
    queue.className = 'pool-queue';
    queue.textContent = '+';
    queue.disabled = endless || item.status === 'failed';
    queue.title = t(endless ? 'queueNoEnd' : 'queueAdd');
    queue.setAttribute('aria-label', t('queueAddName', { name: item.fileName }));
    queue.addEventListener('click', () => actions.queue(item.id));
    head.append(queue);
    const remove = document.createElement('button');
    remove.type = 'button';
    remove.className = 'pool-remove';
    remove.textContent = '×';
    const used = outputsPlaying(slots, item.path, null).length > 0;
    remove.classList.toggle('used', used);
    remove.title = t(item.uploaded ? 'poolRemoveUploaded' : used ? 'poolRemoveUsed' : 'poolRemove');
    remove.setAttribute('aria-label', t('poolRemoveName', { name: item.fileName }));
    remove.addEventListener('click', () => actions.remove(item.id));
    head.append(remove);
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
    return li;
  }

  return {
    render(items, slots, language) {
      // What is being dragged must stay; the next state brings the rest.
      if (drag !== null) return;
      const next = JSON.stringify([language, items, slots.map((slot) => [slot.path, slot.track])]);
      if (next === signature) return;
      signature = next;
      list.replaceChildren(...items.map((item) => row(item, slots)));
    },
  };
}
