import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';

import { notes } from '../.github/release-notes.mjs';

const read = (path) => readFileSync(new URL(`../${path}`, import.meta.url), 'utf8');

// A new version on main is released by itself, so a slip has to show before.
test('the version is the same everywhere and has its notes', () => {
  const { version } = JSON.parse(read('src-tauri/tauri.conf.json'));
  // With a suffix it is a preview: 1.5.0-SNAPSHOT, 1.5.0-beta.2.
  assert.match(version, /^\d+\.\d+\.\d+(-(SNAPSHOT|snapshot|alpha|beta|rc)(\.\d+)?)?$/);
  assert.equal(JSON.parse(read('package.json')).version, version);
  assert.equal(/^version = "(.*)"$/m.exec(read('src-tauri/Cargo.toml'))[1], version);
  assert.equal(/name = "audio-sync-route"\nversion = "(.*)"/.exec(read('src-tauri/Cargo.lock'))[1], version);
  assert.notEqual(notes(read('CHANGELOG.md'), version), '', `CHANGELOG.md has no notes for ${version}`);
});

test('the notes of a release are its own section', () => {
  const changelog = ['# Changelog', '', '## [Unreleased]', '', '## [1.4.0] - 2027-01-02', '', '- Final', '', '## [1.4.0-beta.1] - 2027-01-01', '', '### Added', '', '- Preview', '', '## [1.3.0] - 2026-12-01', ''].join('\n');
  assert.equal(notes(changelog, '1.4.0'), '- Final');
  assert.equal(notes(changelog, '1.4.0-beta.1'), '### Added\n\n- Preview');
  // The last one, an empty one and one that is not there.
  assert.equal(notes(`${changelog}\n- Old\n`, '1.3.0'), '- Old');
  assert.equal(notes(changelog, '1.3.0'), '');
  assert.equal(notes(changelog, '1.4'), '');
  assert.equal(notes(changelog, 'Unreleased'), '');
});
