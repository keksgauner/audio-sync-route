// A snake that plays by itself: the shortest way to the next note, without
// ever biting itself. Only the rules; `idle-picture.ts` draws it.

export interface Cell {
  readonly x: number;
  readonly y: number;
}

export interface Snake {
  readonly width: number;
  readonly height: number;
  /** The head first. */
  readonly body: readonly Cell[];
  readonly food: Cell;
}

const START_LENGTH = 4;
/** Longer, it would fill a small box and get stuck all the time. */
const MAX_LENGTH = 28;
const STEPS: readonly Cell[] = [
  { x: 1, y: 0 },
  { x: 0, y: 1 },
  { x: -1, y: 0 },
  { x: 0, y: -1 },
];

const same = (a: Cell, b: Cell): boolean => a.x === b.x && a.y === b.y;

function freeCell(width: number, height: number, body: readonly Cell[], random: () => number): Cell {
  const free: Cell[] = [];
  for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) if (!body.some((part) => same(part, { x, y }))) free.push({ x, y });
  return free[Math.floor(random() * free.length)] ?? { x: 0, y: 0 };
}

/** A new game; needs a field of at least 6 by 4. */
export function newSnake(width: number, height: number, random: () => number = Math.random): Snake {
  const y = Math.floor(height / 2);
  const body = Array.from({ length: START_LENGTH }, (_, index) => ({ x: START_LENGTH - index, y }));
  return { width, height, body, food: freeCell(width, height, body, random) };
}

/** The first step of the shortest way to the food; without one any free step, `null` if stuck. */
function nextHead({ width, height, body, food }: Snake): Cell | null {
  const head = body[0];
  if (head === undefined) return null;
  const key = (cell: Cell): number => cell.y * width + cell.x;
  // The end of the tail moves on by the time the head gets there.
  const seen = new Set(body.slice(0, -1).map(key));
  const around = (cell: Cell): Cell[] =>
    STEPS.map((step) => ({ x: cell.x + step.x, y: cell.y + step.y })).filter(
      (next) => next.x >= 0 && next.y >= 0 && next.x < width && next.y < height && !seen.has(key(next)),
    );
  const first = around(head);
  let edge = first.map((cell) => ({ cell, start: cell }));
  for (const { cell } of edge) seen.add(key(cell));
  while (edge.length > 0) {
    const found = edge.find(({ cell }) => same(cell, food));
    if (found !== undefined) return found.start;
    const next: typeof edge = [];
    for (const { cell, start } of edge) {
      for (const beside of around(cell)) {
        seen.add(key(beside));
        next.push({ cell: beside, start });
      }
    }
    edge = next;
  }
  return first[0] ?? null;
}

/** One step on. Stuck, it begins anew. */
export function moveSnake(snake: Snake, random: () => number = Math.random): Snake {
  const { width, height, body, food } = snake;
  const head = nextHead(snake);
  if (head === null) return newSnake(width, height, random);
  const eats = same(head, food);
  const grown = [head, ...body];
  const longest = Math.min(MAX_LENGTH, Math.floor((width * height) / 2));
  const next = eats && body.length < longest ? grown : grown.slice(0, -1);
  return { width, height, body: next, food: eats ? freeCell(width, height, next, random) : food };
}
