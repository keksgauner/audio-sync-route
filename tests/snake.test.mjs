import assert from 'node:assert/strict';
import test from 'node:test';

import { moveSnake, newSnake } from '../src/snake.ts';

/** The same numbers each time. */
function numbers(seed) {
  let value = seed;
  return () => (value = (value * 16807) % 2147483647) / 2147483647;
}

test('the snake eats, stays on the field and never bites itself', () => {
  for (const [width, height] of [[6, 4], [14, 9], [40, 12]]) {
    const random = numbers(width);
    let snake = newSnake(width, height, random);
    let eaten = 0;
    for (let step = 0; step < 1500; step++) {
      const next = moveSnake(snake, random);
      if (next.food !== snake.food) eaten += 1;
      snake = next;
      const cells = new Set(snake.body.map(({ x, y }) => `${x},${y}`));
      assert.equal(cells.size, snake.body.length);
      assert.ok(snake.body.every(({ x, y }) => x >= 0 && y >= 0 && x < width && y < height));
      assert.ok(!cells.has(`${snake.food.x},${snake.food.y}`));
      assert.ok(snake.body.length <= 28);
    }
    assert.ok(eaten > 20, `${width}x${height}: ${eaten}`);
  }
});
