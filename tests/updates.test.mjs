import assert from 'node:assert/strict';
import test from 'node:test';

import { toolNewsText, updateTexts } from '../src/updates.ts';

const found = (change = {}) => ({ current: '1.3.4', latest: '1.4.0', newer: true, preview: false, installable: true, url: '', ...change });
const view = (change = {}) => ({ update: null, looking: false, error: '', progress: null, ...change });

test('nothing is said before the first look', () => {
  assert.deepEqual(updateTexts(view()), { status: 'Noch nicht nach einer neuen Version gesucht.', notice: '' });
  assert.equal(updateTexts(view({ looking: true })).status, 'Suche …');
});

test('a newer version is told in both places, a preview as one', () => {
  const text = 'Version 1.4.0 ist erschienen.';
  assert.deepEqual(updateTexts(view({ update: found() })), { status: text, notice: text });
  const preview = updateTexts(view({ update: found({ latest: '1.4.0-beta.1', preview: true }) }));
  assert.equal(preview.notice, 'Vorabversion 1.4.0-beta.1 ist erschienen.');
});

test('the running version is the newest when none is newer', () => {
  const texts = updateTexts(view({ update: found({ latest: '1.3.4', newer: false }) }));
  assert.deepEqual(texts, { status: 'Version 1.3.4 ist die neueste.', notice: '' });
});

test('a failure is not hidden by what was found before', () => {
  const texts = updateTexts(view({ update: found(), error: 'Kein Netz' }));
  assert.deepEqual(texts, { status: 'Kein Netz', notice: 'Kein Netz' });
  assert.equal(updateTexts(view({ update: found({ newer: false }), error: 'Kein Netz' })).status, 'Kein Netz');
});

test('the progress of an installation comes before everything else', () => {
  const loading = updateTexts(view({ update: found(), progress: 40, error: 'alt' }));
  assert.equal(loading.status, 'Version 1.4.0 wird geladen: 40 %');
  assert.equal(updateTexts(view({ update: found(), progress: 100 })).notice, 'Version 1.4.0 wird installiert …');
});

test('a program says whether a newer one is out, each kind in its words', () => {
  assert.equal(toolNewsText(undefined, false, 'app'), '');
  assert.equal(toolNewsText(null, false, 'app'), '');
  assert.equal(toolNewsText(null, true, 'app'), 'Suche …');
  assert.equal(toolNewsText({ latest: '2026.12.12', newer: false }, false, 'app'), 'Das ist die neueste Version.');
  assert.equal(toolNewsText({ latest: '2026.12.12', newer: true }, false, 'app'), 'Version 2026.12.12 ist erschienen.');
  assert.equal(toolNewsText({ latest: '20261210', newer: true }, false, 'build'), 'Ein neuerer Build (20261210) ist erschienen.');
  assert.match(toolNewsText({ latest: '0.43.0', newer: true }, false, 'package'), /^Version 0\.43\.0 ist erschienen\. .*Paketverwaltung\.$/);
});
