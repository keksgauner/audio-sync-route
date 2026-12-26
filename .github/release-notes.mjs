// Prints the section of a version in CHANGELOG.md, for the notes of its release.
// Usage: node release-notes.mjs <version>

import { readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

/** What stands under `## [version]`, up to the next version; empty if there is none. */
export function notes(changelog, version) {
  const lines = changelog.split('\n');
  const start = lines.findIndex((line) => line.startsWith(`## [${version}]`));
  if (start < 0) return '';
  const length = lines.slice(start + 1).findIndex((line) => line.startsWith('## ['));
  return lines.slice(start + 1, length < 0 ? undefined : start + 1 + length).join('\n').trim();
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const version = process.argv[2];
  const text = notes(readFileSync(new URL('../CHANGELOG.md', import.meta.url), 'utf8'), version);
  if (text === '') {
    console.error(`CHANGELOG.md has no section for ${version}`);
    process.exit(1);
  }
  console.log(`${text}\n`);
}
