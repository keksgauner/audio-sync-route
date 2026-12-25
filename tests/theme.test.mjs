import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';

import { parseTheme } from '../src/theme.ts';

test('parseTheme: the system decides unless something else was chosen', () => {
  assert.equal(parseTheme('dark'), 'dark');
  assert.equal(parseTheme('light'), 'light');
  for (const text of ['system', '', 'blue', null]) assert.equal(parseTheme(text), 'system');
});

test('dark looks the same whether the system or the user chose it', () => {
  const css = readFileSync(new URL('../src/styles.css', import.meta.url), 'utf8');
  const colours = (selector) => {
    const start = css.indexOf(`${selector} {`);
    assert.notEqual(start, -1, selector);
    const block = css.slice(css.indexOf('{', start) + 1, css.indexOf('}', start));
    return block.split('\n').map((line) => line.trim()).filter((line) => line.startsWith('--'));
  };
  const system = colours(':root:not([data-theme="light"])');
  assert.ok(system.length > 10);
  assert.deepEqual(colours(':root[data-theme="dark"]'), system);
});
