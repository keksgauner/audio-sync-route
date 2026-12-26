// Says that the app cannot be reached, and for how long: at the top left of the
// window, and in the picture unless that was switched off.

import { formatTime } from './format.ts';
import { t } from './i18n.ts';

/** Whether it is said in the picture too; each browser keeps this for itself. */
const IN_PICTURE_KEY = 'audiosyncroute.connectionInPicture';

export function saidInPicture(): boolean {
  try {
    return localStorage.getItem(IN_PICTURE_KEY) !== 'false';
  } catch {
    return true;
  }
}

export function sayInPicture(wanted: boolean): void {
  try {
    localStorage.setItem(IN_PICTURE_KEY, String(wanted));
  } catch {
    // Not being able to remember the choice is no reason to fail.
  }
}

/** Shows `note` while the app is out of reach. `since` is in ms, null while it answers. */
export function showConnection(note: HTMLElement, since: number | null): void {
  note.hidden = since === null;
  if (since === null) return;
  const time = note.querySelector('.connection-since');
  const text = t('connectionLostSince', { time: formatTime((Date.now() - since) / 1000) });
  if (time !== null && time.textContent !== text) time.textContent = text;
}
