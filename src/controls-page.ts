// The page with the controls in the app's own picture window on Windows.

import * as backend from './backend.ts';
import { getLanguage, isLanguage, setLanguage } from './i18n.ts';
import { createPictureControls, followKeys } from './picture-controls.ts';
import type { PlayerState } from './types.ts';

const POLL_MS = 250;

const root = document.querySelector<HTMLElement>('#controls');
if (root !== null) {
  /** Commands under way; answers of polls would briefly undo what they change. */
  let pending = 0;

  const show = (next: PlayerState): void => {
    if (isLanguage(next.language) && next.language !== getLanguage()) {
      setLanguage(next.language);
      document.documentElement.lang = next.language;
    }
    controls.show(next, 'active');
  };

  const run = async (command: () => Promise<PlayerState>): Promise<void> => {
    pending += 1;
    try {
      show(await command());
    } catch (error) {
      // The app's window tells it as well; here is little room.
      void backend.logFromWindow(error instanceof Error ? error.message : String(error)).catch(() => undefined);
    } finally {
      pending -= 1;
    }
  };

  const controls = createPictureControls(root, {
    run: (command) => void run(command),
    toggleFull: (onlyLeave) => void backend.togglePictureFullscreen(onlyLeave).catch(() => undefined),
  });
  followKeys(controls);

  const poll = async (): Promise<void> => {
    try {
      const next = await backend.getState();
      if (pending === 0) show(next);
    } catch {
      // Asked again in a moment.
    }
    window.setTimeout(() => void poll(), POLL_MS);
  };
  void poll();
}
