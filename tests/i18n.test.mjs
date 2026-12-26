import assert from 'node:assert/strict';
import test from 'node:test';

import { channelLabel, deviceLabel, deviceOptions, formatMs, languageName, trackLabel } from '../src/format.ts';
import { TEXTS, commandError, decimalSeparator, getLanguage, isLanguage, locale, setLanguage, t, translatePage } from '../src/i18n.ts';
import { addressChoices, reachHint } from '../src/remote.ts';
import { droppedText, progressText } from '../src/sources.ts';
import { formatStart, formatTick } from '../src/timeline.ts';

/** Runs `body` in English and goes back to German, whatever happens. */
function inEnglish(body) {
  setLanguage('en');
  try {
    body();
  } finally {
    setLanguage('de');
  }
}

const placeholders = (text) => [...text.matchAll(/\{(\w+)\}/g)].map((match) => match[1]).sort();

test('every text has both versions with the same blanks to fill', () => {
  for (const [key, versions] of Object.entries(TEXTS)) {
    assert.equal(versions.length, 2, key);
    const [german, english] = versions;
    assert.ok(german.trim() !== '' && english.trim() !== '', key);
    assert.deepEqual(placeholders(german), placeholders(english), key);
  }
});

test('t: German at first, English once switched, blanks filled', () => {
  assert.equal(getLanguage(), 'de');
  assert.equal(t('add'), 'Hinzufügen');
  assert.equal(t('output', { number: 3 }), 'Ausgabe 3');
  assert.equal(t('loadingStep', { step: 2, total: 3 }), 'Lade Ausgabe 2 von 3 …');
  // A blank without a value stays visible instead of vanishing.
  assert.equal(t('output', {}), 'Ausgabe {number}');
  inEnglish(() => {
    assert.equal(t('add'), 'Add');
    assert.equal(t('output', { number: 3 }), 'Output 3');
    assert.equal(locale(), 'en-GB');
    assert.equal(decimalSeparator(), '.');
  });
  assert.equal(t('add'), 'Hinzufügen');
  assert.equal(locale(), 'de-DE');
  assert.equal(decimalSeparator(), ',');
});

test('isLanguage: only the two there are', () => {
  assert.equal(isLanguage('de'), true);
  assert.equal(isLanguage('en'), true);
  assert.equal(isLanguage('fr'), false);
  assert.equal(isLanguage(null), false);
  assert.equal(isLanguage(undefined), false);
});

test('the helpers speak English once switched', () => {
  inEnglish(() => {
    assert.equal(languageName('deu'), 'German');
    assert.equal(languageName('ger'), 'German');
    assert.equal(channelLabel(3), '3 channels');
    assert.equal(trackLabel({ id: 1, lang: 'eng', title: null, codec: 'aac', channels: 2 }, 0), 'English · AAC · Stereo');
    assert.equal(trackLabel({ id: 4, lang: null, title: null, codec: null, channels: null }, 3), 'Track 4');
    assert.equal(deviceLabel({ name: 'auto', description: 'Autoselect device', preferred: true }), 'System default');
    assert.equal(deviceOptions([], [], 'alsa/weg').at(-1).label, 'alsa/weg (not available)');
    // What another output plays on cannot be chosen; no device and its own can.
    const taken = deviceOptions([], ['auto', 'none'], 'none', ['auto', 'none']);
    assert.deepEqual(taken.map((option) => option.disabled === true), [false, true]);
    assert.ok(taken[1].label.endsWith(' (taken)'));
    assert.ok(deviceOptions([], ['auto'], 'auto', ['auto']).every((option) => option.disabled !== true));
    assert.equal(formatMs(0.44), '0.4 ms');
    assert.equal(formatMs(-12.34), '-12.3 ms');
    assert.equal(formatStart(120), '0.120 s');
    assert.equal(formatStart(-1500), '−1.500 s');
    assert.equal(formatTick(1.5, 0.5), '0:01.5');
    assert.equal(progressText(1, 3), 'Loading output 2 of 3 …');
    assert.equal(progressText(0, 1), 'Loading …');
    assert.equal(droppedText(1), 'At most 8 outputs are possible. The first 8 are opened. One more source was left out.');
    assert.equal(droppedText(3), 'At most 8 outputs are possible. The first 8 are opened. 3 more sources were left out.');
    assert.deepEqual(
      addressChoices(['192.168.1.5'], '10.0.0.9').map((choice) => choice.label),
      ['All networks', '192.168.1.5', 'This computer only (127.0.0.1)', '10.0.0.9 (not present)'],
    );
    assert.equal(reachHint('192.168.1.5'), 'Open this address in the browser of another device on the same network.');
    assert.equal(reachHint('127.0.0.1'), '');
  });
  // And German again afterwards.
  assert.equal(languageName('deu'), 'Deutsch');
  assert.equal(formatMs(0.44), '0,4 ms');
  assert.equal(formatStart(120), '0,120 s');
});

test('commandError: the message of the language, German if that one is missing', () => {
  const both = { de: 'Unbekannte Ausgabe: 9', en: 'Unknown output: 9' };
  assert.equal(commandError(both, 'de'), 'Unbekannte Ausgabe: 9');
  assert.equal(commandError(both, 'en'), 'Unknown output: 9');
  assert.equal(commandError({ de: 'Nur deutsch' }, 'en'), 'Nur deutsch');
  // Tauri itself rejects with plain text.
  assert.equal(commandError('invalid args', 'en'), 'invalid args');
  assert.equal(commandError(new Error('kaputt'), 'de'), 'kaputt');
  assert.equal(commandError(null, 'de'), 'null');
});

/** Just enough of an element for `translatePage`. */
function fakeElement(attributes) {
  return {
    attributes: { ...attributes },
    textContent: '',
    getAttribute(name) {
      return this.attributes[name] ?? null;
    },
    setAttribute(name, value) {
      this.attributes[name] = value;
    },
  };
}

test('translatePage: content, tooltip and label are set from their keys', () => {
  const button = fakeElement({ 'data-i18n-title': 'stop', 'data-i18n-label': 'stop' });
  const heading = fakeElement({ 'data-i18n': 'settings' });
  const unknown = fakeElement({ 'data-i18n': 'toString', 'data-i18n-title': 'gibtEsNicht' });
  unknown.textContent = 'bleibt';
  const all = [button, heading, unknown];
  const root = {
    querySelectorAll(selector) {
      const attribute = selector.slice(1, -1);
      return all.filter((el) => attribute in el.attributes);
    },
  };
  inEnglish(() => translatePage(root));
  assert.equal(heading.textContent, 'Settings');
  assert.equal(button.attributes.title, 'Stop');
  assert.equal(button.attributes['aria-label'], 'Stop');
  // A key there is no text for leaves the element as it is.
  assert.equal(unknown.textContent, 'bleibt');
  assert.equal(unknown.attributes.title, undefined);
  translatePage(root);
  assert.equal(heading.textContent, 'Einstellungen');
  assert.equal(button.attributes.title, 'Stopp');
});
