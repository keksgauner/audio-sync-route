// How the remote control's page and the browser windows with the picture know
// of each other. A channel instead of the windows' handles: it also finds the
// windows again after the page was loaded anew.

/**
 * `ask`: which windows are there? `close`: the window `id` should go, or all
 * of them. `open`, `closed`: what the window `id` says of itself.
 */
export type Message = { kind: 'ask' } | { kind: 'close'; id: string | null } | { kind: 'open' | 'closed'; id: string };

const CHANNEL = 'audiosyncroute.picture';
/** Each window loads the film for itself, and a browser keeps only few connections to one address. */
export const MAX_PICTURE_WINDOWS = 4;

/** What the page needs of a `BroadcastChannel`. */
export interface Line {
  postMessage(message: Message): void;
  onmessage: ((event: MessageEvent) => void) | null;
}

export interface PictureLink {
  /** The windows that show the picture, in the order they came. */
  readonly windows: readonly string[];
  /** Whether the picture is in a window of its own. */
  readonly detached: boolean;
  /** Opens one more window; false if the browser blocked it. */
  open(): boolean;
  /** Closes one window, or all of them. */
  close(id?: string): void;
}

/** Tells windows apart; `crypto.randomUUID` is missing without HTTPS. */
function newId(): string {
  return `${Date.now().toString(36)}-${Math.random().toString(36).slice(2)}`;
}

/** The page's end. `changed` is called when a window came or went. */
export function linkPictureWindows(
  changed: () => void,
  line: Line = new BroadcastChannel(CHANNEL),
  // A new name each time, else the browser would load the same window again.
  openWindow: () => unknown = () => window.open('/picture.html', `${CHANNEL}.${newId()}`, 'popup,width=960,height=540'),
): PictureLink {
  let windows: readonly string[] = [];
  const set = (next: readonly string[]): void => {
    if (next.length === windows.length) return;
    windows = next;
    changed();
  };
  line.onmessage = ({ data }: MessageEvent<Message>) => {
    if (data.kind === 'open' && !windows.includes(data.id)) set([...windows, data.id]);
    else if (data.kind === 'closed') set(windows.filter((id) => id !== data.id));
  };
  line.postMessage({ kind: 'ask' });
  return {
    get windows() {
      return windows;
    },
    get detached() {
      return windows.length > 0;
    },
    // The window reports itself once it is there; until then the picture stays in the page.
    open: () => openWindow() !== null,
    close(id) {
      line.postMessage({ kind: 'close', id: id ?? null });
      // Not left to the window's answer: it may be gone without a word.
      set(id === undefined ? [] : windows.filter((other) => other !== id));
    },
  };
}

/** The window's end: tells the page that it is there, and goes when told to. */
export function announcePictureWindow(
  line: Line = new BroadcastChannel(CHANNEL),
  close: () => void = () => window.close(),
  id: string = newId(),
): { leave(): void; back(): void } {
  const here = (): void => line.postMessage({ kind: 'open', id });
  line.onmessage = ({ data }: MessageEvent<Message>) => {
    if (data.kind === 'ask') here();
    else if (data.kind === 'close' && (data.id === null || data.id === id)) close();
  };
  here();
  return { leave: () => line.postMessage({ kind: 'closed', id }), back: here };
}
