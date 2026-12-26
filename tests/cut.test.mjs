import assert from 'node:assert/strict';
import test from 'node:test';

import { cutValues, formatCut, moveEdge, nearestEdge } from '../src/cut.ts';

test('moveEdge: neither past the other edge nor past the ends', () => {
  const cut = { start: 10, end: 20 };
  assert.deepEqual(moveEdge(cut, 'start', 12.34, 60.04), { start: 12.3, end: 20 });
  assert.deepEqual(moveEdge(cut, 'start', -3, 60.04), { start: 0, end: 20 });
  assert.deepEqual(moveEdge(cut, 'start', 40, 60.04), { start: 19.9, end: 20 });
  assert.deepEqual(moveEdge(cut, 'end', 5, 60.04), { start: 10, end: 10.1 });
  assert.deepEqual(moveEdge(cut, 'end', 99, 60.04), { start: 10, end: 60.04 });
});

test('cutValues: a side at its end is not cut', () => {
  assert.deepEqual(cutValues({ start: 0, end: 60.04 }, 60.04), { start: null, end: null });
  assert.deepEqual(cutValues({ start: 1, end: 60 }, 60.04), { start: 1, end: 60 });
});

test('nearestEdge and formatCut', () => {
  assert.equal(nearestEdge({ start: 10, end: 20 }, 14), 'start');
  assert.equal(nearestEdge({ start: 10, end: 20 }, 40), 'end');
  assert.equal(formatCut(83.5), '1:23,5');
  assert.equal(formatCut(59.96), '1:00');
});
