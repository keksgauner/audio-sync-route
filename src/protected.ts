// Messages about copy-protected pages: they end with the address, which only a
// browser can play.

import { t } from './i18n.ts';

/** The address a message about copy protection names, `null` for any other message. */
export function protectedAddress(message: string): string | null {
  return /\(DRM\).*: (https?:\/\/\S+)$/.exec(message)?.[1] ?? null;
}

/** The message in `className`, with a button that opens the address if it is about copy protection. */
export function messageLine(tag: 'p' | 'span', className: string, message: string, open: (address: string) => void): HTMLElement {
  const line = document.createElement(tag);
  line.className = className;
  line.textContent = message;
  const address = protectedAddress(message);
  if (address === null) return line;
  const button = document.createElement('button');
  button.type = 'button';
  button.className = 'open-protected';
  button.textContent = t('openProtected');
  button.addEventListener('click', () => open(address));
  line.append(' ', button);
  return line;
}
