import test from 'node:test';
import assert from 'node:assert/strict';

import {
  freeOutput,
  MAX_OUTPUTS,
  MIN_OUTPUTS,
  compareNames,
  droppedText,
  fileNameOf,
  isStreamAddress,
  limitSources,
  parseAddresses,
  planLoads,
  planOutputs,
  progressText,
  sortByFileName,
} from '../src/sources.ts';

test('fileNameOf: last part of a path, on Linux and Windows', () => {
  assert.equal(fileNameOf('/home/user/Filme/Film.mkv'), 'Film.mkv');
  assert.equal(fileNameOf('C:\\Users\\user\\Musik\\Teil 1.mp3'), 'Teil 1.mp3');
  assert.equal(fileNameOf('C:\\Users/user\\gemischt/Teil 2.mp3'), 'Teil 2.mp3');
  assert.equal(fileNameOf('Film.mkv'), 'Film.mkv');
  assert.equal(fileNameOf('/home/user/Ordner/'), 'Ordner');
});

test('compareNames: numbers count as numbers', () => {
  assert.ok(compareNames('Teil 2', 'Teil 10') < 0);
  assert.ok(compareNames('Teil 10', 'Teil 2') > 0);
  assert.ok(compareNames('Folge 09', 'Folge 10') < 0);
  assert.equal(compareNames('Teil 2', 'Teil 2'), 0);
});

test('compareNames: case and umlauts do not split the order, but equal-looking names stay apart', () => {
  assert.ok(compareNames('apfel', 'Birne') < 0);
  assert.ok(compareNames('Äpfel', 'Birne') < 0);
  assert.notEqual(compareNames('film.mkv', 'Film.mkv'), 0);
  assert.equal(compareNames('film.mkv', 'Film.mkv'), -compareNames('Film.mkv', 'film.mkv'));
});

test('sortByFileName: by file name in natural order, whatever the folder', () => {
  const picked = [
    '/b/Hörspiel 10 Türkisch.mp3',
    '/c/Hörspiel 2 Englisch.mp3',
    '/a/hörspiel 1 Deutsch.mp3',
    '/a/Hörspiel 3 Französisch.mp3',
  ];
  assert.deepEqual(sortByFileName(picked), [
    '/a/hörspiel 1 Deutsch.mp3',
    '/c/Hörspiel 2 Englisch.mp3',
    '/a/Hörspiel 3 Französisch.mp3',
    '/b/Hörspiel 10 Türkisch.mp3',
  ]);
  assert.equal(picked[0], '/b/Hörspiel 10 Türkisch.mp3', 'the argument is left as it was');
});

test('sortByFileName: the same name in two folders keeps a fixed order', () => {
  const sorted = ['/z/ton.mp3', '/a/ton.mp3'];
  assert.deepEqual(sortByFileName(sorted), ['/a/ton.mp3', '/z/ton.mp3']);
  assert.deepEqual(sortByFileName([...sorted].reverse()), ['/a/ton.mp3', '/z/ton.mp3']);
});

test('limitSources: the first eight, and how many were left out', () => {
  const ten = Array.from({ length: 10 }, (_, index) => `f${index}`);
  assert.deepEqual(limitSources(ten), { sources: ten.slice(0, 8), dropped: 2 });
  assert.deepEqual(limitSources(['a', 'b']), { sources: ['a', 'b'], dropped: 0 });
  assert.deepEqual(limitSources([]), { sources: [], dropped: 0 });
  assert.equal(MAX_OUTPUTS, 8);
});

test('isStreamAddress: a protocol, "://" and something behind it', () => {
  for (const address of [
    'https://cdn.example.org/live/master.m3u8',
    'http://192.168.1.20:8080/stream',
    'rtsp://user:pass@kamera.local/1',
    'rtmp://example.org/app/key',
    'srt://example.org:9000?streamid=a',
    'udp://@239.0.0.1:1234',
    'rtp://239.0.0.1:5004',
    'mms://example.org/radio',
    'HTTPS://EXAMPLE.ORG/A',
  ]) {
    assert.equal(isStreamAddress(address), true, address);
  }
  for (const text of ['', 'example.org/stream', '/home/user/Film.mkv', 'C:\\Filme\\Film.mkv', 'https://', '://x', 'https://a b', 'kein stream']) {
    assert.equal(isStreamAddress(text), false, text);
  }
});

test('parseAddresses: one per line, trimmed, blank lines ignored, order kept', () => {
  const text = '  https://b.example.org/de.m3u8  \n\n\thttps://a.example.org/en.m3u8\r\n   \nrtsp://kamera.local/1\n';
  assert.deepEqual(parseAddresses(text), {
    addresses: ['https://b.example.org/de.m3u8', 'https://a.example.org/en.m3u8', 'rtsp://kamera.local/1'],
    invalidLines: [],
  });
});

test('parseAddresses: lines without "://" are reported with their line number', () => {
  assert.deepEqual(parseAddresses('https://a.example.org/x\n\nexample.org/y\n/home/user/z.mkv'), {
    addresses: ['https://a.example.org/x'],
    invalidLines: [3, 4],
  });
  assert.deepEqual(parseAddresses('kein stream'), { addresses: [], invalidLines: [1] });
});

test('parseAddresses: nothing entered gives nothing', () => {
  assert.deepEqual(parseAddresses(''), { addresses: [], invalidLines: [] });
  assert.deepEqual(parseAddresses(' \n\t\n'), { addresses: [], invalidLines: [] });
});

test('parseAddresses: the same address twice stays twice', () => {
  assert.equal(parseAddresses('https://a/x\nhttps://a/x').addresses.length, 2);
});

test('planOutputs: more sources than outputs appends outputs', () => {
  assert.deepEqual(planOutputs(2, 4), { remove: [], add: 2 });
  assert.deepEqual(planOutputs(2, 8), { remove: [], add: 6 });
  assert.deepEqual(planOutputs(3, 3), { remove: [], add: 0 });
});

test('planOutputs: fewer sources than outputs removes from the end', () => {
  assert.deepEqual(planOutputs(5, 2), { remove: [4, 3, 2], add: 0 });
  assert.deepEqual(planOutputs(8, 7), { remove: [7], add: 0 });
});

test('planOutputs: the main output is never removed', () => {
  assert.deepEqual(planOutputs(5, 2, 4), { remove: [3, 2, 1], add: 0 });
  assert.deepEqual(planOutputs(4, 3, 3), { remove: [2], add: 0 });
  assert.deepEqual(planOutputs(4, 2, 1), { remove: [3, 2], add: 0 });
});

test('planLoads: one source goes to the main output first', () => {
  assert.deepEqual(planLoads(3, ['/film.mkv'], 2), [
    { slot: 2, source: '/film.mkv' },
    { slot: 0, source: '/film.mkv' },
    { slot: 1, source: '/film.mkv' },
  ]);
  assert.deepEqual(planLoads(2, ['/a.mp3', '/b.mp3'], 1), [
    { slot: 0, source: '/a.mp3' },
    { slot: 1, source: '/b.mp3' },
  ]);
});

test('planOutputs: one source plays on the outputs there are', () => {
  assert.deepEqual(planOutputs(5, 1), { remove: [], add: 0 });
  assert.deepEqual(planOutputs(2, 1), { remove: [], add: 0 });
  assert.deepEqual(planOutputs(2, 0), { remove: [], add: 0 });
});

test('planOutputs: never without and never above eight outputs', () => {
  assert.equal(MIN_OUTPUTS, 1);
  assert.deepEqual(planOutputs(1, 1), { remove: [], add: 0 });
  assert.deepEqual(planOutputs(1, 3), { remove: [], add: 2 });
  assert.deepEqual(planOutputs(2, 2), { remove: [], add: 0 });
  assert.deepEqual(planOutputs(2, 12), { remove: [], add: 6 });
  assert.deepEqual(planOutputs(8, 12), { remove: [], add: 0 });
  for (let outputs = 1; outputs <= 8; outputs++) {
    for (let sources = 0; sources <= 10; sources++) {
      const plan = planOutputs(outputs, sources);
      const result = outputs - plan.remove.length + plan.add;
      assert.ok(result >= 1 && result <= 8, `${outputs} outputs, ${sources} sources`);
      assert.ok(plan.remove.length === 0 || plan.add === 0);
      assert.ok(plan.remove.every((index) => index >= 2), 'outputs 1 and 2 always stay');
      if (sources >= 2 && sources <= 8) assert.equal(result, sources);
    }
  }
});

test('planLoads: one source goes to every output, in index order', () => {
  assert.deepEqual(planLoads(3, ['/film.mkv']), [
    { slot: 0, source: '/film.mkv' },
    { slot: 1, source: '/film.mkv' },
    { slot: 2, source: '/film.mkv' },
  ]);
});

test('planLoads: several sources go to one output each, in the given order', () => {
  assert.deepEqual(planLoads(3, ['c', 'a', 'b']), [
    { slot: 0, source: 'c' },
    { slot: 1, source: 'a' },
    { slot: 2, source: 'b' },
  ]);
  assert.deepEqual(planLoads(2, ['a', 'b', 'c']).map((step) => step.slot), [0, 1], 'never beyond the outputs there are');
  assert.deepEqual(planLoads(2, []), []);
});

test('planOutputs and planLoads together: four files on two outputs, two files on five', () => {
  const four = ['1', '2', '3', '4'];
  const grow = planOutputs(2, four.length);
  assert.deepEqual(grow, { remove: [], add: 2 });
  assert.deepEqual(planLoads(2 + grow.add, four).map((step) => `${step.slot}:${step.source}`), ['0:1', '1:2', '2:3', '3:4']);

  const two = ['1', '2'];
  const shrink = planOutputs(5, two.length);
  assert.deepEqual(shrink.remove, [4, 3, 2]);
  assert.deepEqual(planLoads(5 - shrink.remove.length, two).map((step) => `${step.slot}:${step.source}`), ['0:1', '1:2']);
});

test('progressText', () => {
  assert.equal(progressText(0, 3), 'Lade Ausgabe 1 von 3 …');
  assert.equal(progressText(1, 3), 'Lade Ausgabe 2 von 3 …');
  assert.equal(progressText(0, 1), 'Lade …');
});

test('droppedText', () => {
  assert.equal(droppedText(1), 'Es sind höchstens 8 Ausgaben möglich. Geöffnet werden die ersten 8. Eine weitere Quelle wurde ausgelassen.');
  assert.equal(droppedText(3), 'Es sind höchstens 8 Ausgaben möglich. Geöffnet werden die ersten 8. 3 weitere Quellen wurden ausgelassen.');
});

test('freeOutput: the empty main output first, then the first empty one', () => {
  assert.equal(freeOutput([false, false], 0), 0);
  assert.equal(freeOutput([false, false], 1), 1);
  assert.equal(freeOutput([true, false, false], 0), 1);
  assert.equal(freeOutput([false, true], 1), 0);
  assert.equal(freeOutput([true, true], 0), null);
});
