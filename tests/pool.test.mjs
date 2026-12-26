import assert from 'node:assert/strict';
import test from 'node:test';

import { currentChoice, outputsPlaying, parseChoice, playedRange, poolChoices, poolMatches, queuePlace } from '../src/pool.ts';

const film = { id: 3, path: '/a/film.mkv', fileName: 'film.mkv', status: 'ready', tracks: [{ id: 1 }, { id: 2 }] };
const slots = [
  { path: '/a/film.mkv', track: 2 },
  { path: null, track: null },
  { path: '/a/film.mkv', track: 1 },
];

test('outputsPlaying: by track, or any track of the entry', () => {
  assert.deepEqual(outputsPlaying(slots, film.path, 2), [0]);
  assert.deepEqual(outputsPlaying(slots, film.path, null), [0, 2]);
  assert.deepEqual(outputsPlaying(slots, '/b', null), []);
});

test('poolChoices: every track of what is ready, and back again', () => {
  const items = [film, { ...film, id: 4, status: 'loading', tracks: [] }];
  const choices = poolChoices(items, (track) => `T${track.id}`);
  assert.deepEqual(choices, [
    { value: '3:1', label: 'film.mkv · T1' },
    { value: '3:2', label: 'film.mkv · T2' },
  ]);
  assert.deepEqual(parseChoice(choices[1].value), { item: 3, track: 2 });
  assert.equal(parseChoice(''), null);
});

test('currentChoice: what the output plays, if the pool has it', () => {
  assert.equal(currentChoice([film], slots[0]), '3:2');
  assert.equal(currentChoice([film], slots[1]), '');
  assert.equal(currentChoice([], slots[0]), '');
});

test('poolMatches: every word, in the name, the address or a track', () => {
  const track = { id: 1, lang: 'deu', title: 'Kommentar', codec: 'aac', channels: 2 };
  const items = [
    { ...film, tracks: [track] },
    { ...film, id: 4, path: 'https://example.org/watch', fileName: 'Lied', tracks: [] },
  ];
  const ids = (text) => poolMatches(items, text).map((item) => item.id);
  assert.deepEqual(ids('  '), [3, 4]);
  assert.deepEqual(ids('FILM'), [3]);
  assert.deepEqual(ids('kommentar film'), [3]);
  assert.deepEqual(ids('example'), [4]);
  assert.deepEqual(ids('film lied'), []);
});

test('playedRange: the length, or the part that is played', () => {
  const item = { duration: 240, clipStart: null, clipEnd: null };
  assert.equal(playedRange(item), '4:00');
  assert.equal(playedRange({ ...item, clipStart: 30 }), '0:30–4:00');
  assert.equal(playedRange({ ...item, clipEnd: 90 }), '0:00–1:30');
});

test('queuePlace: before the entry whose middle is below, or at the end', () => {
  const boxes = [{ top: 100, bottom: 140 }, { top: 144, bottom: 184 }];
  assert.equal(queuePlace(50, boxes), 0);
  assert.equal(queuePlace(119, boxes), 0);
  assert.equal(queuePlace(130, boxes), 1);
  assert.equal(queuePlace(170, boxes), 2);
  assert.equal(queuePlace(10, []), 0);
});
