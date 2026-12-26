// What stands in the picture's place where there is none: a snake that
// collects notes by itself, with the title and what kind of source it is.

import { t } from './i18n.ts';
import { moveSnake, newSnake, type Snake } from './snake.ts';
import type { PlayerState } from './types.ts';

/** One step of the snake, in ms. */
const STEP_MS = 140;
/** Size of a field, in CSS pixels. */
const CELL = 22;

export interface IdlePicture {
  /** Shows what the main output plays, or nothing with `null`. It only moves while that plays. */
  show(state: PlayerState | null): void;
}

export function createIdlePicture(root: HTMLElement): IdlePicture {
  const canvas = document.createElement('canvas');
  // Nothing in it that would have to be read out: the caption says it.
  canvas.setAttribute('aria-hidden', 'true');
  const caption = document.createElement('p');
  const kind = document.createElement('span');
  kind.className = 'tag';
  const title = document.createElement('span');
  title.className = 'idle-title';
  caption.append(kind, title);
  root.append(canvas, caption);
  root.hidden = true;

  const calm = window.matchMedia('(prefers-reduced-motion: reduce)');
  let snake: Snake | null = null;
  let timer: number | undefined;

  function draw(): void {
    const context = canvas.getContext('2d');
    const { clientWidth, clientHeight } = root;
    const columns = Math.floor(clientWidth / CELL);
    const rows = Math.floor(clientHeight / CELL);
    if (context === null || columns < 6 || rows < 4) return;
    if (snake === null || snake.width !== columns || snake.height !== rows) snake = newSnake(columns, rows);
    const ratio = window.devicePixelRatio || 1;
    const [width, height] = [Math.round(clientWidth * ratio), Math.round(clientHeight * ratio)];
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
    }
    context.setTransform(ratio, 0, 0, ratio, (width - columns * CELL * ratio) / 2, (height - rows * CELL * ratio) / 2);
    context.clearRect(-CELL, -CELL, clientWidth + 2 * CELL, clientHeight + 2 * CELL);
    const accent = getComputedStyle(root).getPropertyValue('--accent').trim() || '#4a90e2';
    context.fillStyle = accent;
    snake.body.forEach((part, index) => {
      context.globalAlpha = Math.max(1 - index / 34, 0.2);
      context.beginPath();
      context.roundRect(part.x * CELL + 2, part.y * CELL + 2, CELL - 4, CELL - 4, index === 0 ? 8 : 5);
      context.fill();
    });
    context.globalAlpha = 1;
    context.fillStyle = '#e8eaee';
    context.font = `${CELL - 2}px sans-serif`;
    context.textAlign = 'center';
    context.textBaseline = 'middle';
    context.fillText('♪', (snake.food.x + 0.5) * CELL, (snake.food.y + 0.5) * CELL);
  }

  function step(): void {
    if (document.hidden) return;
    if (snake !== null) snake = moveSnake(snake);
    draw();
  }

  new ResizeObserver(() => {
    if (!root.hidden) draw();
  }).observe(root);

  return {
    show(state) {
      const main = state?.slots[state.master];
      root.hidden = state === null || main?.path == null;
      const moves = !root.hidden && state?.playing === true && !calm.matches;
      if (moves && timer === undefined) timer = window.setInterval(step, STEP_MS);
      if (!moves) {
        window.clearInterval(timer);
        timer = undefined;
      }
      if (root.hidden || state === null || main == null) return;
      const label = t(state.live ? 'idleLive' : main.isStream ? 'idleStream' : main.hasVideo ? 'idleFilm' : 'idleMusic');
      if (kind.textContent !== label) kind.textContent = label;
      kind.classList.toggle('live', state.live);
      const name = main.fileName ?? '';
      if (title.textContent !== name) title.textContent = name;
      if (!moves) draw();
    },
  };
}
