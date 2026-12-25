import assert from 'node:assert/strict';
import test from 'node:test';

import { columnHeights, decodePeaks, shown, visiblePart } from '../src/waveform.ts';

test('decodePeaks: one number per byte', () => {
  assert.deepEqual([...decodePeaks('AP/+')], [0, 255, 254]);
  assert.deepEqual([...decodePeaks('Zg==')], [102]);
  assert.equal(decodePeaks('').length, 0);
});

test('visiblePart: the part of the clip inside the view', () => {
  // Clip from 100 to 600, view from 0 to 300.
  assert.deepEqual(visiblePart(100, 500, 0, 300), { left: 0, width: 200 });
  // Scrolled into the middle of the clip.
  assert.deepEqual(visiblePart(100, 500, 250, 300), { left: 150, width: 300 });
  // The clip ends inside the view.
  assert.deepEqual(visiblePart(100, 500, 500, 300), { left: 400, width: 100 });
  // A short clip is shown whole.
  assert.deepEqual(visiblePart(100, 50, 0, 300), { left: 0, width: 50 });
});

test('visiblePart: nothing outside the view, a margin widens it', () => {
  assert.equal(visiblePart(1000, 500, 0, 300), null);
  assert.equal(visiblePart(0, 100, 400, 300), null);
  assert.equal(visiblePart(0, 0, 0, 300), null);
  assert.deepEqual(visiblePart(1000, 500, 0, 300, 800), { left: 0, width: 100 });
  assert.deepEqual(visiblePart(0, 5000, 1000, 300, 200), { left: 800, width: 700 });
});

test('columnHeights: the loudest peak of the time each column covers', () => {
  // 25 ms each: 4 peaks are a tenth of a second.
  const peaks = Uint8Array.from([0, 255, 0, 0, 64, 0, 0, 0]);
  // 10 px per second: one column is 100 ms, four peaks.
  const wide = columnHeights(peaks, 25, 0, 10, 2);
  assert.deepEqual([...wide].map((h) => h.toFixed(2)), ['1.00', '0.50']);
  // 40 px per second: one column per peak.
  const exact = columnHeights(peaks, 25, 0, 40, 8);
  assert.deepEqual([...exact].map((h) => h.toFixed(2)), ['0.00', '1.00', '0.00', '0.00', '0.50', '0.00', '0.00', '0.00']);
});

test('columnHeights: zoomed in past the peaks, from the middle, and past the end', () => {
  const peaks = Uint8Array.from([0, 255, 64, 0]);
  // 80 px per second: two columns per peak.
  const fine = columnHeights(peaks, 25, 0, 80, 8);
  assert.deepEqual([...fine].map((h) => h.toFixed(2)), ['0.00', '0.00', '1.00', '1.00', '0.50', '0.50', '0.00', '0.00']);
  // Starting 50 ms in: the third peak comes first; past the end there is nothing.
  const late = columnHeights(peaks, 25, 0.05, 40, 4);
  assert.deepEqual([...late].map((h) => h.toFixed(2)), ['0.50', '0.00', '0.00', '0.00']);
  assert.equal(columnHeights(peaks, 25, 0, 0, 4).every((h) => h === 0), true);
  assert.equal(columnHeights(peaks, 25, 0, 40, 0).length, 0);
});

test('shown: quiet sound is lifted, the ends stay', () => {
  assert.equal(shown(0), 0);
  assert.equal(shown(1), 1);
  assert.equal(shown(0.25), 0.5);
  assert.equal(shown(7), 1);
  assert.equal(shown(-1), 0);
});
