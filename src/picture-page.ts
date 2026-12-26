// A browser window that shows only the film's picture with its controls, for
// example on a projector. It follows the app by itself, so it goes on without
// the page that opened it.

import * as backend from './backend.ts';
import { createBrowserPicture, pictureViewText } from './browser-picture.ts';
import { saidInPicture, showConnection } from './connection.ts';
import { controlTakenBefore, rememberControl } from './control.ts';
import { isLanguage, setLanguage, t } from './i18n.ts';
import { createIdlePicture } from './idle-picture.ts';
import { createPictureControls, followKeys, hideWhenIdle, toggleFullscreen } from './picture-controls.ts';
import { announcePictureWindow } from './picture-link.ts';
import type { PlayerState } from './types.ts';

/** How often the app is asked what is loaded and where it is, in ms. */
const POLL_MS = 500;

const video = document.querySelector<HTMLVideoElement>('#picture-video');
const note = document.querySelector<HTMLElement>('#picture-note');
const idleRoot = document.querySelector<HTMLElement>('#idle-picture');
const bar = document.querySelector<HTMLElement>('#controls');
const connection = document.querySelector<HTMLElement>('#connection');

if (video !== null && note !== null && bar !== null && idleRoot !== null && connection !== null) {
  let state: PlayerState | null = null;
  let lost = false;
  let lastContact = Date.now();
  const tellConnection = (): void => {
    const words = connection.querySelector('.connection-text');
    if (words !== null) words.textContent = t('connectionLost');
    // Before anything was loaded the note in the middle says it.
    showConnection(connection, lost && state !== null && saidInPicture() ? lastContact : null);
  };
  // Of its own, because a poll without an answer can take a while.
  window.setInterval(tellConnection, 1000);
  let controlTaken = controlTakenBefore();
  /** Commands under way; answers of polls would briefly undo what they change. */
  let pending = 0;
  // The whole page, so that the controls come along.
  const fill = (onlyLeave = false): void => toggleFullscreen(document.documentElement, video, onlyLeave);
  const picture = createBrowserPicture(video, render, fill);

  const run = async (command: () => Promise<PlayerState>): Promise<void> => {
    pending += 1;
    try {
      state = await command();
      controls.say('');
    } catch (error) {
      controls.say(error instanceof Error ? error.message : String(error));
    } finally {
      pending -= 1;
      render();
    }
  };
  const controls = createPictureControls(bar, {
    run: (command) => void run(command),
    toggleFull: fill,
    takeControl() {
      controlTaken = true;
      rememberControl(true);
      render();
    },
  });
  followKeys(controls);
  hideWhenIdle(document.body);
  const idlePicture = createIdlePicture(idleRoot);

  function render(): void {
    if (note === null || state === null) return;
    const view = picture.update(state);
    const main = state.slots[state.master];
    // A film the browser may not or cannot show runs at the computer; that is said instead.
    const idle = view === 'none' && main?.path != null && (!main.hasVideo || state.live);
    idlePicture.show(idle ? state : null);
    const text = idle ? '' : view !== 'none' ? pictureViewText(view) : t(main?.path == null ? 'pictureHere' : main.hasVideo ? 'pictureAtComputer' : 'noPicture');
    if (note.textContent !== text) note.textContent = text;
    const title = main?.fileName ?? 'Video Audio Sync Route';
    if (document.title !== title) document.title = title;
    controls.show(state, !state.allowControl ? 'locked' : controlTaken ? 'active' : 'watching');
  }

  const poll = async (): Promise<void> => {
    try {
      const next = await backend.getState();
      lost = false;
      lastContact = Date.now();
      if (pending === 0) {
        state = next;
        if (isLanguage(state.language)) {
          setLanguage(state.language);
          document.documentElement.lang = state.language;
        }
        render();
      }
    } catch (error) {
      lost = true;
      if (state === null) note.textContent = error instanceof Error ? error.message : String(error);
      // Otherwise the picture stays and waits for the app.
    }
    tellConnection();
    window.setTimeout(() => void poll(), POLL_MS);
  };

  const link = announcePictureWindow();
  window.addEventListener('pagehide', () => link.leave());
  // Brought back by the browser's back button, the page was not loaded anew.
  window.addEventListener('pageshow', (event) => {
    if (event.persisted) link.back();
  });
  void poll();
}
