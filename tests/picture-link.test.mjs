import assert from 'node:assert/strict';
import test from 'node:test';

import { announcePictureWindow, linkPictureWindow } from '../src/picture-link.ts';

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

test('the page follows its picture window opening and closing', () => {
  const line = lines();
  const seen = [];
  const page = linkPictureWindow(() => seen.push(page.detached), line(), () => ({}));
  assert.equal(page.open(), true);
  assert.equal(page.detached, false);
  const shown = announcePictureWindow(line(), () => shown.leave());
  assert.equal(page.detached, true);
  shown.leave();
  assert.deepEqual(seen, [true, false]);
});

test('the page takes the picture back by closing the window', () => {
  const line = lines();
  let closed = 0;
  const page = linkPictureWindow(() => {}, line(), () => ({}));
  announcePictureWindow(line(), () => closed++);
  page.close();
  assert.equal(closed, 1);
  assert.equal(page.detached, false);
});

test('a page loaded anew finds the window that is still open', () => {
  const line = lines();
  announcePictureWindow(line(), () => {});
  const page = linkPictureWindow(() => {}, line(), () => ({}));
  assert.equal(page.detached, true);
});

test('a blocked window is told', () => {
  const page = linkPictureWindow(() => {}, lines()(), () => null);
  assert.equal(page.open(), false);
  assert.equal(page.detached, false);
});
