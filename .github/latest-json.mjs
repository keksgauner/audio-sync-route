// Writes latest.json, which tells the installed apps about a release: where the
// file for each kind of installation is, and its signature.
// Usage: node latest-json.mjs <version> <folder with the .sig files> <address of the release's files>

import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { basename, join } from 'node:path';
import { pathToFileURL } from 'node:url';

/** What the updater looks for, and how the installer for it ends. */
const KINDS = [
  ['linux-x86_64-deb', '_amd64.deb'],
  ['linux-aarch64-deb', '_arm64.deb'],
  ['linux-x86_64-rpm', '.x86_64.rpm'],
  ['linux-aarch64-rpm', '.aarch64.rpm'],
  ['linux-x86_64-appimage', '_amd64.AppImage'],
  ['linux-aarch64-appimage', '_aarch64.AppImage'],
  ['windows-x86_64-nsis', '_x64-setup.exe'],
  ['windows-aarch64-nsis', '_arm64-setup.exe'],
  ['windows-x86_64-msi', '_x64_en-US.msi'],
  ['windows-aarch64-msi', '_arm64_en-US.msi'],
];

/** `signatures`: file name of each installer to the text of its `.sig` file. */
export function manifest(version, signatures, address, date = new Date()) {
  const platforms = {};
  for (const [kind, ending] of KINDS) {
    const found = Object.keys(signatures).filter((name) => name.endsWith(ending));
    if (found.length !== 1) throw new Error(`${kind}: ${found.length} files ending in ${ending}, expected one`);
    // GitHub puts dots in place of the blanks in the names of a release's files.
    const url = `${address}/${encodeURIComponent(found[0].replaceAll(' ', '.'))}`;
    platforms[kind] = { signature: signatures[found[0]].trim(), url };
  }
  return { version, pub_date: date.toISOString(), platforms };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [version, folder, address] = process.argv.slice(2);
  const signatures = {};
  for (const path of readdirSync(folder, { recursive: true })) {
    if (path.endsWith('.sig')) signatures[basename(path, '.sig')] = readFileSync(join(folder, path), 'utf8');
  }
  writeFileSync('latest.json', `${JSON.stringify(manifest(version, signatures, address), null, 2)}\n`);
}
