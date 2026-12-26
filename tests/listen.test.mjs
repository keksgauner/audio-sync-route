import assert from 'node:assert/strict';
import test from 'node:test';

import {
  DEAD_BAND_S,
  MAX_RATE_CHANGE,
  MAX_SAMPLES,
  SEEK_ABOVE_S,
  addSample,
  clockOffset,
  linkedVolume,
  listenTarget,
  nextSeekLead,
  parseDelay,
  positionAt,
  steer,
  parseVolume,
  playableSinks,
} from '../src/listen.ts';

/** An answer for local time `at` ms that took `trip` ms; the app is `offset` s ahead of local time. */
function answer(at, trip, offset, { playing = true, skew = 0 } = {}) {
  // `skew` moves the moment the app answered away from the middle, as a slow way back does.
  return { sentAt: at - trip / 2, receivedAt: at + trip / 2, position: offset + (at + skew) / 1000, playing, speed: 1 };
}

const close = (actual, expected, tolerance, label) =>
  assert.ok(Math.abs(actual - expected) <= tolerance, `${label ?? ''} ${actual} is not within ${tolerance} of ${expected}`);

test('clockOffset: the answers that came back fastest count', () => {
  assert.equal(clockOffset([]), null);
  const samples = [
    answer(1000, 4, 100),
    // Slow and off: held up on the way.
    answer(1500, 180, 100, { skew: 70 }),
    answer(2000, 6, 100),
    answer(2500, 5, 100),
    answer(3000, 90, 100, { skew: -40 }),
  ];
  close(clockOffset(samples), 100, 0.001);
  close(positionAt(samples, 5000), 105, 0.001);
});

test('addSample: keeps the last few, starts afresh after a seek, a pause or a start', () => {
  let samples = [];
  for (let i = 0; i < MAX_SAMPLES + 5; i++) samples = addSample(samples, answer(1000 + i * 500, 5, 100));
  assert.equal(samples.length, MAX_SAMPLES);
  assert.equal(samples.at(-1).sentAt, 1000 + (MAX_SAMPLES + 4) * 500 - 2.5);
  // A little late is no jump.
  samples = addSample(samples, answer(9000, 5, 100.02));
  assert.equal(samples.length, MAX_SAMPLES);
  // A slow answer may be off by half its trip without counting as a jump.
  samples = addSample(samples, answer(9500, 600, 100, { skew: 250 }));
  assert.equal(samples.length, MAX_SAMPLES);
  // Sought forward by a minute.
  samples = addSample(samples, answer(10000, 5, 160));
  assert.equal(samples.length, 1);
  close(positionAt(samples, 10000), 170, 0.001);
  // Paused: the position stands, whatever the time.
  samples = addSample(samples, { sentAt: 10498, receivedAt: 10502, position: 170.5, playing: false, speed: 1 });
  assert.equal(samples.length, 1);
  assert.equal(positionAt(samples, 99999), 170.5);
  samples = addSample(samples, { sentAt: 10998, receivedAt: 11002, position: 170.5, playing: false, speed: 1 });
  assert.equal(samples.length, 2);
  // Sought while paused.
  samples = addSample(samples, { sentAt: 11498, receivedAt: 11502, position: 30, playing: false, speed: 1 });
  assert.equal(samples.length, 1);
  assert.equal(positionAt(samples, 99999), 30);
  // Started again.
  samples = addSample(samples, answer(12000, 4, 18));
  assert.equal(samples.length, 1);
  assert.equal(positionAt([], 0), null);
});

test('listenTarget: the start of the output and the delay of this device', () => {
  assert.equal(listenTarget(60, 0, 0), 60);
  // The output starts 4 s into the timeline.
  assert.equal(listenTarget(60, 4000, 0), 56);
  assert.equal(listenTarget(60, -500, 0), 60.5);
  // Headphones that sound 200 ms late are fed 200 ms ahead.
  assert.equal(listenTarget(60, 4000, 200), 56.2);
});

test('steer: jump for big gaps, a little faster or slower for small ones, nothing when close', () => {
  assert.deepEqual(steer(0), { kind: 'rate', rate: 1 });
  assert.deepEqual(steer(DEAD_BAND_S), { kind: 'rate', rate: 1 });
  assert.deepEqual(steer(-DEAD_BAND_S), { kind: 'rate', rate: 1 });
  // Behind: faster. Ahead: slower.
  const behind = steer(-0.02);
  assert.equal(behind.kind, 'rate');
  close(behind.rate, 1.01, 1e-9);
  close(steer(0.02).rate, 0.99, 1e-9);
  // Never more than the limit.
  close(steer(-0.1).rate, 1 + MAX_RATE_CHANGE, 1e-9);
  close(steer(0.1).rate, 1 - MAX_RATE_CHANGE, 1e-9);
  assert.deepEqual(steer(SEEK_ABOVE_S + 0.01), { kind: 'seek' });
  assert.deepEqual(steer(-3), { kind: 'seek' });
  assert.deepEqual(steer(Number.NaN), { kind: 'seek' });
});

test('nextSeekLead: learns how long a jump takes on this device', () => {
  // 120 ms behind after a jump: aim 120 ms further ahead next time.
  close(nextSeekLead(0.1, -0.12), 0.22, 1e-9);
  // Ahead: less lead, but never negative.
  close(nextSeekLead(0.1, 0.04), 0.06, 1e-9);
  assert.equal(nextSeekLead(0.1, 0.5), 0);
  assert.equal(nextSeekLead(1.9, -3), 2);
  assert.equal(nextSeekLead(0.3, Number.NaN), 0.3);
});

test('parseDelay: whole milliseconds within bounds, 0 for anything else', () => {
  assert.equal(parseDelay('120'), 120);
  assert.equal(parseDelay(' -80 '), -80);
  assert.equal(parseDelay('12,6'), 13);
  assert.equal(parseDelay(''), 0);
  assert.equal(parseDelay('abc'), 0);
  assert.equal(parseDelay('99999'), 5000);
  assert.equal(parseDelay('-99999'), -5000);
});

test('parseVolume: 0 to 100, full for anything else', () => {
  assert.equal(parseVolume('35'), 35);
  assert.equal(parseVolume('0'), 0);
  assert.equal(parseVolume('140'), 100);
  assert.equal(parseVolume('-3'), 0);
  assert.equal(parseVolume(''), 100);
  assert.equal(parseVolume('laut'), 100);
});

test('playableSinks: outputs one can choose, without the stand-ins for the default', () => {
  const device = (kind, deviceId, label = '') => ({ kind, deviceId, label });
  const headset = device('audiooutput', 'abc', 'Kopfhörer');
  assert.deepEqual(
    playableSinks([
      device('audioinput', 'mic', 'Mikrofon'),
      device('audiooutput', 'default', 'Standard'),
      device('audiooutput', 'communications', 'Kommunikation'),
      device('audiooutput', ''),
      headset,
    ]),
    [headset],
  );
});

test('linkedVolume: both volumes together, on the curve mpv uses', () => {
  assert.equal(linkedVolume(100, 100), 1);
  assert.equal(linkedVolume(50, 100), 0.125);
  assert.equal(linkedVolume(100, 50), 0.125);
  assert.equal(linkedVolume(0, 100), 0);
  assert.equal(linkedVolume(100, 0), 0);
  assert.equal(linkedVolume(Number.NaN, 100), 1);
  assert.ok(Math.abs(linkedVolume(50, 100, 6.0206) - 0.25) < 1e-4);
  assert.equal(linkedVolume(100, 100, 6), 1);
});

test('a browser shows the picture only of an allowed film it can read', async () => {
  const { pictureSource } = await import('../src/listen.ts');
  const state = (path, more = {}) => ({
    master: 1,
    allowPicture: true,
    showVideo: true,
    slots: [
      { path: '/a/other.mp4', isStream: false, live: false, duration: 60, hasVideo: true },
      { path, isStream: false, live: false, duration: 60, hasVideo: true, ...more },
    ],
    ...more.state,
  });
  assert.equal(pictureSource(state('/a/Film.MKV')), '/a/Film.MKV');
  assert.equal(pictureSource(state('/a/film.mp4')), '/a/film.mp4');
  assert.equal(pictureSource(state('/a/film.avi')), null);
  assert.equal(pictureSource(state('/a/song.mp4', { hasVideo: false })), null);
  const page = 'https://x/watch?v=1';
  assert.equal(pictureSource(state(page, { isStream: true })), page);
  assert.equal(pictureSource(state(page, { isStream: true, live: true })), null);
  assert.equal(pictureSource(state(page, { isStream: true, duration: 0 })), null);
  assert.equal(pictureSource(state('rtsp://camera/1', { isStream: true })), null);
  assert.equal(pictureSource(state('/a/film.mp4', { state: { allowPicture: false } })), null);
  assert.equal(pictureSource(state('/a/film.mp4', { state: { showVideo: false } })), null);
  assert.equal(pictureSource(state(null)), null);
  assert.equal(pictureSource(null), null);
});

test('testMelody: a WAV file that is heard and never overdriven', async () => {
  const { testMelody } = await import('../src/listen.ts');
  const bytes = testMelody(8000);
  const text = (from, to) => String.fromCharCode(...bytes.slice(from, to));
  assert.equal(text(0, 4) + text(8, 16) + text(36, 40), 'RIFFWAVEfmt data');
  const view = new DataView(bytes.buffer);
  assert.equal(view.getUint32(40, true), bytes.length - 44);
  assert.equal(view.getUint32(4, true), bytes.length - 8);
  let peak = 0;
  for (let at = 44; at < bytes.length; at += 2) peak = Math.max(peak, Math.abs(view.getInt16(at, true)));
  assert.ok(peak > 3000 && peak < 32_767, String(peak));
});

test('at another speed the clock moves faster and gaps count in real time', () => {
  const at = (now, position, speed = 2) => ({ sentAt: now - 2, receivedAt: now + 2, position, playing: true, speed });
  let samples = [];
  for (let i = 0; i < 4; i++) samples = addSample(samples, at(1000 + i * 500, 50 + i));
  assert.equal(samples.length, 4);
  close(positionAt(samples, 4000), 56, 0.001);
  // Changed the speed: what the clock said before does not count any more.
  samples = addSample(samples, at(3000, 54, 1));
  assert.equal(samples.length, 1);
  close(positionAt(samples, 4000), 55, 0.001);
  assert.deepEqual(steer(0, 1.5), { kind: 'rate', rate: 1.5 });
  close(steer(0.02, 2).rate, 1.98, 1e-9);
});

test('heightChoices: what the video has, or the common ones and the chosen one', async () => {
  const { heightChoices } = await import('../src/listen.ts');
  assert.deepEqual(heightChoices([360, 1080, 2160], 720), [2160, 1080, 360]);
  assert.deepEqual(heightChoices([], 900), [2160, 1440, 1080, 900, 720, 480, 360]);
  assert.equal(heightChoices([], null).length, 6);
});
