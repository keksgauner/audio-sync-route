import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';

import { protectedAddress } from '../src/protected.ts';

// The address is read from the app's own message, so both must stay in step.
test('the address is found in both messages about copy protection, and in no other', () => {
  const rust = readFileSync(new URL('../src-tauri/src/error.rs', import.meta.url), 'utf8');
  const messages = [...rust.matchAll(/"([^"\n]*\(DRM\)[^"\n]*)"/g)].map(([, text]) => text.replace(/\{(0|url)\}$/, 'https://www.example.org/watch/1?a=b'));
  assert.equal(messages.length, 2);
  for (const message of messages) assert.equal(protectedAddress(message), 'https://www.example.org/watch/1?a=b');
  assert.equal(protectedAddress('The stream cannot be played: https://www.example.org/'), null);
});
