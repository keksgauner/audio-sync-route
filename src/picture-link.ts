// How the remote control's page and the browser window with the picture know
// of each other. A channel instead of the window's handle: it also finds the
// window again after the page was loaded anew.

/** `ask`: is the window there? `close`: it should go. `open`, `closed`: what the window says of itself. */
type Message = 'ask' | 'close' | 'open' | 'closed';

const CHANNEL = 'audiosyncroute.picture';

/** What the page needs of a `BroadcastChannel`. */
export interface Line {
  postMessage(message: Message): void;
  onmessage: ((event: MessageEvent) => void) | null;
}

export interface PictureLink {
  /** Whether the picture is in its own window. */
  readonly detached: boolean;
  /** Opens the window; false if the browser blocked it. */
  open(): boolean;
  close(): void;
}

/** The page's end. `changed` is called when the window came or went. */
export function linkPictureWindow(
  changed: () => void,
  line: Line = new BroadcastChannel(CHANNEL),
  openWindow: () => unknown = () => window.open('/picture.html', CHANNEL, 'popup,width=960,height=540'),
): PictureLink {
  let detached = false;
  const set = (next: boolean): void => {
    if (detached === next) return;
    detached = next;
    changed();
  };
  line.onmessage = ({ data }) => {
    if (data === 'open') set(true);
    else if (data === 'closed') set(false);
  };
  line.postMessage('ask');
  return {
    get detached() {
      return detached;
    },
    // The window reports itself once it is there; until then the picture stays in the page.
    open: () => openWindow() !== null,
    close() {
      line.postMessage('close');
      // Not left to the window's answer: it may be gone without a word.
      set(false);
    },
  };
}

/** The window's end: tells the page that it is there, and goes when told to. */
export function announcePictureWindow(line: Line = new BroadcastChannel(CHANNEL), close: () => void = () => window.close()): { leave(): void } {
  line.onmessage = ({ data }) => {
    if (data === 'ask') line.postMessage('open');
    else if (data === 'close') close();
  };
  line.postMessage('open');
  return { leave: () => line.postMessage('closed') };
}
