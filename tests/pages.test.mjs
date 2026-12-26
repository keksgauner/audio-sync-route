import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import test from 'node:test';

import { TEXTS } from '../src/i18n.ts';

const root = new URL('../', import.meta.url);
const pages = readdirSync(root).filter((name) => name.endsWith('.html'));
const plain = (text) => text.replaceAll('&quot;', '"').replaceAll('&lt;', '<').replaceAll('&gt;', '>').replaceAll('&amp;', '&');
/** Which attribute of the element holds the text of `data-i18n-…`. */
const HOLDS = { 'data-i18n-label': 'aria-label', 'data-i18n-title': 'title', 'data-i18n-placeholder': 'placeholder' };

// The pages hold the German text and the key to the English one; both must stay in step.
test('every text in the pages is the German one of its key', () => {
  let checked = 0;
  for (const page of pages) {
    const html = readFileSync(new URL(page, root), 'utf8');
    for (const [tag, , rest] of html.matchAll(/<([a-z0-9]+)\s([^>]*data-i18n[^>]*)>/g)) {
      const attributes = Object.fromEntries([...rest.matchAll(/([\w-]+)="([^"]*)"/g)].map(([, name, value]) => [name, plain(value)]));
      for (const [name, key] of Object.entries(attributes)) {
        if (!name.startsWith('data-i18n')) continue;
        const where = `${page}: ${name}="${key}"`;
        assert.ok(Object.hasOwn(TEXTS, key), `${where} is not in i18n.ts`);
        if (name === 'data-i18n') {
          // Only where the element holds nothing but its text.
          const content = /^([^<]*)<\//.exec(html.slice(html.indexOf(tag) + tag.length));
          if (content !== null) assert.equal(plain(content[1]).trim(), TEXTS[key][0], where);
        } else {
          assert.ok(Object.hasOwn(HOLDS, name), `${where}: unknown kind`);
          assert.equal(attributes[HOLDS[name]], TEXTS[key][0], where);
        }
        checked += 1;
      }
    }
  }
  assert.ok(checked > 100, `only ${checked} texts found`);
});

// A name read aloud must not stay German where its tooltip is translated.
test('a translated tooltip comes with a translated name', () => {
  for (const page of pages) {
    const html = readFileSync(new URL(page, root), 'utf8');
    for (const [tag] of html.matchAll(/<[a-z0-9]+\s[^>]*data-i18n-title[^>]*>/g)) {
      if (tag.includes('aria-label=')) assert.ok(tag.includes('data-i18n-label='), `${page}: ${tag.slice(0, 90)}`);
    }
  }
});
