import assert from 'node:assert/strict';
import test from 'node:test';

import { clampGain, fullGain, gainLabel, louder, peakDb, peaksBetween } from '../src/gain.ts';
import { setLanguage } from '../src/i18n.ts';

test('gainLabel: with its sign', () => {
  setLanguage('en');
  assert.deepEqual([3, -4.5, 0, -0.01].map(gainLabel), ['+3 dB', '−4.5 dB', '0 dB', '0 dB']);
});

test('clampGain: within what the app takes', () => {
  assert.deepEqual([30, -30, 2.5, Number.NaN].map(clampGain), [24, -24, 2.5, 0]);
});

test('fullGain: up to the loudest place, never beyond it', () => {
  const quiet = Uint8Array.from([0, 64, 20]);
  assert.ok(Math.abs(peakDb(quiet) + 12.007) < 0.01);
  assert.equal(fullGain(quiet), 12);
  assert.equal(fullGain(Uint8Array.from([255])), 0);
  assert.equal(fullGain(Uint8Array.from([0])), 0);
  assert.equal(peakDb(Uint8Array.from([])), null);
});

test('louder: the height as it is drawn, and whether it distorts', () => {
  assert.ok(Math.abs(louder(0.5, 12.0412).height - 1) < 1e-4);
  assert.equal(louder(0.5, 12).over, false);
  assert.deepEqual(louder(0.5, 13), { height: 1, over: true });
  assert.equal(louder(1, 0).over, false);
});

test('peaksBetween: only the part that plays', () => {
  const peaks = Uint8Array.from([1, 2, 3, 4]);
  assert.deepEqual([...peaksBetween(peaks, 500, 0.5, 1.5)], [2, 3]);
  assert.deepEqual([...peaksBetween(peaks, 500, null, null)], [1, 2, 3, 4]);
});
