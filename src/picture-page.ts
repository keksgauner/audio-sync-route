// The browser window that shows only the film's picture, for example on a
// projector. It follows the app by itself, so it goes on without the page
// that opened it.

import * as backend from './backend.ts';
import { createBrowserPicture, pictureViewText } from './browser-picture.ts';
import { isLanguage, setLanguage, t } from './i18n.ts';
import { announcePictureWindow } from './picture-link.ts';
import type { PlayerState } from './types.ts';

/** How often the app is asked what is loaded, in ms. */
const POLL_MS = 700;

const video = document.querySelector<HTMLVideoElement>('#picture-video');
const note = document.querySelector<HTMLElement>('#picture-note');

if (video !== null && note !== null) {
  let state: PlayerState | null = null;
  const picture = createBrowserPicture(video, render);

  function render(): void {
    if (note === null || state === null) return;
    const view = picture.update(state);
    const main = state.slots[state.master];
    const text = view !== 'none' ? pictureViewText(view) : t(main?.path == null ? 'pictureHere' : main.hasVideo ? 'pictureAtComputer' : 'noPicture');
    if (note.textContent !== text) note.textContent = text;
    const title = main?.fileName ?? 'Video Audio Sync Route';
    if (document.title !== title) document.title = title;
  }

  const poll = async (): Promise<void> => {
    try {
      state = await backend.getState();
      if (isLanguage(state.language)) {
        setLanguage(state.language);
        document.documentElement.lang = state.language;
      }
      render();
    } catch (error) {
      if (state === null) note.textContent = error instanceof Error ? error.message : String(error);
      // Otherwise the picture stays and waits for the app.
    }
    window.setTimeout(() => void poll(), POLL_MS);
  };

  // As in the app's picture window; a double-click is the picture's own, Esc the browser's.
  document.addEventListener('keydown', (event) => {
    if (event.key.toLowerCase() !== 'f' || event.ctrlKey || event.metaKey || event.altKey) return;
    if (document.fullscreenElement) void document.exitFullscreen();
    else void video.requestFullscreen?.().catch(() => undefined);
  });
  const link = announcePictureWindow();
  window.addEventListener('pagehide', () => link.leave());
  void poll();
}
