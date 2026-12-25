// Dialog that asks for stream addresses: several lines for the whole set of
// outputs, or one line for a single output.

import { t } from './i18n.ts';
import { parseAddresses } from './sources.ts';

/** Where the addresses entered last are kept, to offer them again. */
const STORAGE_KEY = 'audiosyncroute.streamAddresses';

function required<T extends HTMLElement>(root: ParentNode, selector: string): T {
  const el = root.querySelector<T>(selector);
  if (!el) throw new Error(`missing element: ${selector}`);
  return el;
}

function remembered(): string {
  try {
    return localStorage.getItem(STORAGE_KEY) ?? '';
  } catch {
    // Storage can be switched off; then nothing is offered.
    return '';
  }
}

function remember(addresses: string[]): void {
  try {
    localStorage.setItem(STORAGE_KEY, addresses.join('\n'));
  } catch {
    // Not being able to remember the addresses is no reason to fail.
  }
}

export interface StreamDialog {
  /** Asks for one address per output. Resolves with at least one address, or null if cancelled. */
  askMany(): Promise<string[] | null>;
  /** Asks for addresses for the pool. */
  askPool(): Promise<string[] | null>;
  /** Asks for the address of one output. `current` is offered as the start value. */
  askOne(title: string, current: string): Promise<string | null>;
}

export function createStreamDialog(dialog: HTMLDialogElement): StreamDialog {
  const form = required<HTMLFormElement>(dialog, '#stream-form');
  const title = required<HTMLElement>(dialog, '#stream-title');
  const label = required<HTMLLabelElement>(dialog, '#stream-label');
  const area = required<HTMLTextAreaElement>(dialog, '#stream-addresses');
  const line = required<HTMLInputElement>(dialog, '#stream-address');
  const manyHint = required<HTMLElement>(dialog, '#stream-hint');
  const errorText = required<HTMLElement>(dialog, '#stream-error');
  const cancelButton = required<HTMLButtonElement>(dialog, '#stream-cancel');

  let settle: ((addresses: string[] | null) => void) | null = null;
  let many = true;
  let result: string[] | null = null;

  function field(): HTMLTextAreaElement | HTMLInputElement {
    return many ? area : line;
  }

  /** Checks what was entered. Returns the addresses, or shows why it will not do. */
  function validate(): string[] | null {
    const parsed = parseAddresses(field().value);
    if (parsed.invalidLines.length > 0) {
      const entered = parsed.addresses.length + parsed.invalidLines.length;
      // With a single line there is no need to say which one is meant.
      errorText.textContent = entered > 1 ? t('lineError', { line: parsed.invalidLines[0], text: t('notAnAddress') }) : t('notAnAddress');
      return null;
    }
    if (parsed.addresses.length === 0) {
      errorText.textContent = t('enterAddress');
      return null;
    }
    return parsed.addresses;
  }

  form.addEventListener('submit', (event) => {
    // Nothing is sent anywhere; the dialog only hands the addresses back.
    event.preventDefault();
    const addresses = validate();
    if (addresses === null) {
      field().focus();
      return;
    }
    if (many) remember(addresses);
    result = addresses;
    dialog.close();
  });

  for (const input of [area, line]) {
    input.addEventListener('input', () => {
      errorText.textContent = '';
    });
  }
  // In the text area Enter starts a new line, so Ctrl+Enter opens.
  area.addEventListener('keydown', (event) => {
    if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      form.requestSubmit();
    }
  });

  cancelButton.addEventListener('click', () => dialog.close());
  // Also fires for the Escape key.
  dialog.addEventListener('close', () => {
    settle?.(result);
    settle = null;
  });

  function ask(heading: string, wantMany: boolean, start: string, hint = t('streamHint')): Promise<string[] | null> {
    if (dialog.open) return Promise.resolve(null);
    many = wantMany;
    result = null;
    title.textContent = heading;
    area.hidden = !many;
    line.hidden = many;
    manyHint.hidden = !many;
    manyHint.textContent = hint;
    label.htmlFor = field().id;
    errorText.textContent = '';
    field().value = start;
    dialog.showModal();
    field().focus();
    // Ready to be replaced by typing or pasting.
    field().select();
    return new Promise((resolve) => {
      settle = resolve;
    });
  }

  return {
    askMany: () => ask(t('openStream'), true, remembered()),
    askPool: () => ask(t('poolAddStreams'), true, '', t('poolStreamHint')),
    askOne: async (heading, current) => (await ask(heading, false, current))?.[0] ?? null,
  };
}
