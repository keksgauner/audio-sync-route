import assert from 'node:assert/strict';
import test from 'node:test';

import { manifest } from '../.github/latest-json.mjs';

const app = 'Video Audio Sync Route';
const files = [
  `${app}_1.3.0_amd64.deb`,
  `${app}_1.3.0_arm64.deb`,
  `${app}-1.3.0-1.x86_64.rpm`,
  `${app}-1.3.0-1.aarch64.rpm`,
  `${app}_1.3.0_amd64.AppImage`,
  `${app}_1.3.0_aarch64.AppImage`,
  `${app}_1.3.0_x64-setup.exe`,
  `${app}_1.3.0_arm64-setup.exe`,
  `${app}_1.3.0_x64_en-US.msi`,
  `${app}_1.3.0_arm64_en-US.msi`,
];
const signatures = Object.fromEntries(files.map((name) => [name, `sig of ${name}\n`]));

test('every kind of installation finds its own file', () => {
  const { version, platforms } = manifest('1.3.0', signatures, 'https://x/v1.3.0');
  assert.equal(version, '1.3.0');
  assert.equal(Object.keys(platforms).length, files.length);
  assert.equal(new Set(Object.values(platforms).map(({ url }) => url)).size, files.length);
  assert.deepEqual(platforms['windows-x86_64-nsis'], {
    signature: `sig of ${app}_1.3.0_x64-setup.exe`,
    url: 'https://x/v1.3.0/Video.Audio.Sync.Route_1.3.0_x64-setup.exe',
  });
});

test('a release with a file missing is not announced', () => {
  const { [files[0]]: _, ...rest } = signatures;
  assert.throws(() => manifest('1.3.0', rest, 'https://x'), /linux-x86_64-deb/);
});

test('a preview is announced like any version', () => {
  const preview = Object.fromEntries(files.map((name) => [name.replace('1.3.0', '1.4.0-beta.1'), 'sig']));
  const { version, platforms } = manifest('1.4.0-beta.1', preview, 'https://x/v1.4.0-beta.1');
  assert.equal(version, '1.4.0-beta.1');
  assert.equal(platforms['linux-x86_64-rpm'].url, 'https://x/v1.4.0-beta.1/Video.Audio.Sync.Route-1.4.0-beta.1-1.x86_64.rpm');
  assert.equal(platforms['windows-aarch64-msi'].url, 'https://x/v1.4.0-beta.1/Video.Audio.Sync.Route_1.4.0-beta.1_arm64_en-US.msi');
});

test('two files for one kind of installation are not announced', () => {
  const twice = { ...signatures, [`${app}_1.2.9_amd64.deb`]: 'old' };
  assert.throws(() => manifest('1.3.0', twice, 'https://x'), /linux-x86_64-deb: 2 files/);
});
