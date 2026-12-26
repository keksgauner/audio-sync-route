import assert from 'node:assert/strict';
import test from 'node:test';

import { announcePictureWindow, linkPictureWindows } from '../src/picture-link.ts';

/** Lines that hear each other, but not themselves, like `BroadcastChannel`. */
function lines() {
  const all = [];
  return () => {
    const line = {
      onmessage: null,
      postMessage: (data) => all.filter((other) => other !== line).forEach((other) => other.onmessage?.({ data })),
    };
    all.push(line);
    return line;
  };
}

const link = (line, seen = []) => {
  const page = linkPictureWindows(() => seen.push(page.windows.length), line, () => ({}));
  return page;
};

test('the page follows its picture windows opening and closing', () => {
  const line = lines();
  const seen = [];
  const page = link(line(), seen);
  assert.equal(page.open(), true);
  assert.equal(page.detached, false);
  const first = announcePictureWindow(line(), () => {}, 'a');
  const second = announcePictureWindow(line(), () => {}, 'b');
  assert.deepEqual(page.windows, ['a', 'b']);
  first.leave();
  assert.deepEqual(page.windows, ['b']);
  assert.equal(page.detached, true);
  second.leave();
  assert.deepEqual(seen, [1, 2, 1, 0]);
});

test('the page closes one window or all of them', () => {
  const line = lines();
  const closed = [];
  const page = link(line());
  for (const id of ['a', 'b', 'c']) announcePictureWindow(line(), () => closed.push(id), id);
  page.close('b');
  assert.deepEqual(closed, ['b']);
  assert.deepEqual(page.windows, ['a', 'c']);
  page.close();
  assert.equal(page.detached, false);
  assert.deepEqual(closed.slice(1), ['a', 'b', 'c']);
});

test('a page loaded anew finds the windows that are still open, each once', () => {
  const line = lines();
  announcePictureWindow(line(), () => {}, 'a');
  announcePictureWindow(line(), () => {}, 'b');
  const page = linkPictureWindows(() => {}, line(), () => ({}));
  line().postMessage({ kind: 'ask' });
  assert.deepEqual(page.windows, ['a', 'b']);
});

test('a window that comes back reports itself again', () => {
  const line = lines();
  const page = link(line());
  const shown = announcePictureWindow(line(), () => {}, 'a');
  shown.leave();
  shown.back();
  assert.deepEqual(page.windows, ['a']);
});

test('a blocked window is told', () => {
  const page = linkPictureWindows(() => {}, lines()(), () => null);
  assert.equal(page.open(), false);
  assert.equal(page.detached, false);
});
