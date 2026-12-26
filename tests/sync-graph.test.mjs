import test from 'node:test';
import assert from 'node:assert/strict';

import { TRACE_MS, lagOf, scaleFor, syncView, toneOf, withSample } from '../src/sync-graph.ts';

test('a delay and lagging behind both swing to plus', () => {
  assert.equal(lagOf(0, 0), 0);
  assert.equal(lagOf(300, 0), 300);
  // Ahead of where it should be is earlier: minus.
  assert.equal(lagOf(0, 15), -15);
  assert.equal(lagOf(0, -15), 15);
  assert.equal(lagOf(300, null), null);
});

test('the scale is even on both sides and holds every value', () => {
  assert.equal(scaleFor([]), 50);
  assert.equal(scaleFor([10, -20]), 50);
  assert.equal(scaleFor([-48]), 100);
  assert.equal(scaleFor([2000]), 2500);
  assert.ok(scaleFor([400_000]) >= 400_000);
});

test('the trace forgets what is too old', () => {
  let trace = withSample([], { at: 0, value: 1 });
  trace = withSample(trace, { at: 1000, value: null });
  assert.equal(trace.length, 2);
  trace = withSample(trace, { at: TRACE_MS + 500, value: 3 });
  assert.deepEqual(trace.map((sample) => sample.at), [1000, TRACE_MS + 500]);
});

test('the colour tells whether it plays when it should', () => {
  assert.equal(toneOf(0), 'good');
  assert.equal(toneOf(-20), 'good');
  assert.equal(toneOf(35), 'early');
  assert.equal(toneOf(-35), 'late');
});

test('an unknown view falls back to the first one', () => {
  assert.equal(syncView('line'), 'line');
  assert.equal(syncView('gone'), 'both');
  assert.equal(syncView(null), 'both');
});
