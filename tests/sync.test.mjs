import test from 'node:test';
import assert from 'node:assert/strict';
import { estimateOffset, toMono } from '../src/sync.ts';

const RATE = 8000;

// Deterministic noise so the test does not depend on Math.random.
function noise(length, seed) {
  const out = new Float32Array(length);
  let s = seed;
  for (let i = 0; i < length; i++) {
    s = (s * 1664525 + 1013904223) >>> 0;
    out[i] = s / 2 ** 31 - 1;
  }
  return out;
}

function shifted(src, lag, length, noiseSeed) {
  const n = noise(length, noiseSeed);
  const out = new Float32Array(length);
  for (let i = 0; i < length; i++) {
    const j = i - lag;
    out[i] = 0.6 * (j >= 0 && j < src.length ? src[j] : 0) + 0.2 * n[i];
  }
  return out;
}

test('B trailing A yields a negative offset', () => {
  const a = noise(RATE * 5, 1);
  const b = shifted(a, 1234, RATE * 5, 2);
  const r = estimateOffset(a, b, RATE, 5000);
  assert.ok(r);
  assert.equal(Math.round((r.offsetMs * RATE) / 1000), -1234);
  assert.ok(r.confidence > 8);
});

test('B leading A yields a positive offset', () => {
  const b = noise(RATE * 5, 3);
  const a = shifted(b, 400, RATE * 5, 4);
  const r = estimateOffset(a, b, RATE, 5000);
  assert.ok(r);
  assert.equal(Math.round((r.offsetMs * RATE) / 1000), 400);
});

test('unrelated signals give low confidence', () => {
  const r = estimateOffset(noise(RATE * 5, 5), noise(RATE * 5, 6), RATE, 5000);
  assert.ok(r);
  assert.ok(r.confidence < 8);
});

test('too short input is rejected', () => {
  assert.equal(estimateOffset(new Float32Array(10), new Float32Array(10), RATE, 1000), null);
});

test('toMono averages channels and reduces the rate', () => {
  const left = new Float32Array(48000).fill(1);
  const right = new Float32Array(48000).fill(0);
  const mono = toMono([left, right], 48000, RATE, 60);
  assert.equal(mono.length, RATE);
  assert.ok(Math.abs(mono[100] - 0.5) < 1e-6);
});
