// File picker for the browser remote: the files live on the computer that
// runs the application, so the folders are listed by the backend.

import { listDir, type FilePicker } from './backend.ts';
import type { DirEntry, DirListing } from './types.ts';

function byName(a: DirEntry, b: DirEntry): number {
  return a.name.localeCompare(b.name, 'de', { numeric: true, sensitivity: 'base' });
}

function required<T extends HTMLElement>(root: ParentNode, selector: string): T {
  const el = root.querySelector<T>(selector);
  if (!el) throw new Error(`missing element: ${selector}`);
  return el;
}

/** Wires up the dialog and returns the function that opens it. */
export function createFileBrowser(dialog: HTMLDialogElement): FilePicker {
  const pathText = required<HTMLElement>(dialog, '#browser-path');
  const errorText = required<HTMLElement>(dialog, '#browser-error');
  const list = required<HTMLUListElement>(dialog, '#browser-list');
  const cancelButton = required<HTMLButtonElement>(dialog, '#browser-cancel');

  let settle: ((path: string | null) => void) | null = null;
  let chosen: string | null = null;
  /** Folder shown last, so the next opening starts where the user left. */
  let lastPath: string | null = null;
  /** Guards against a slow answer overwriting a newer listing. */
  let requestId = 0;

  function row(label: string, kind: 'up' | 'dir' | 'file', onClick: () => void): HTMLLIElement {
    const item = document.createElement('li');
    const button = document.createElement('button');
    button.type = 'button';
    button.className = `entry ${kind}`;
    const name = document.createElement('span');
    name.className = 'entry-name';
    name.textContent = label;
    button.append(name);
    if (kind === 'dir') button.setAttribute('aria-label', `Ordner ${label}`);
    button.addEventListener('click', onClick);
    item.append(button);
    return item;
  }

  function note(text: string): HTMLLIElement {
    const item = document.createElement('li');
    item.className = 'browser-note';
    item.textContent = text;
    return item;
  }

  function renderListing(listing: DirListing): void {
    pathText.textContent = listing.path;
    const rows: HTMLLIElement[] = [];
    const parent = listing.parent;
    if (parent !== null) rows.push(row('Übergeordneter Ordner', 'up', () => void show(parent, false)));
    const dirs = listing.entries.filter((entry) => entry.isDir).sort(byName);
    const files = listing.entries.filter((entry) => !entry.isDir).sort(byName);
    for (const dir of dirs) rows.push(row(dir.name, 'dir', () => void show(dir.path, false)));
    for (const file of files) {
      rows.push(
        row(file.name, 'file', () => {
          chosen = file.path;
          dialog.close();
        }),
      );
    }
    if (dirs.length + files.length === 0) rows.push(note('Dieser Ordner enthält keine passenden Dateien.'));
    list.replaceChildren(...rows);
    list.scrollTop = 0;
    // The clicked row is gone; keep the keyboard focus inside the list.
    (list.querySelector<HTMLButtonElement>('button') ?? cancelButton).focus();
  }

  async function show(path: string | null, fallBackToStart: boolean): Promise<void> {
    const id = ++requestId;
    errorText.textContent = '';
    dialog.setAttribute('aria-busy', 'true');
    try {
      const listing = await listDir(path);
      if (id !== requestId || !dialog.open) return;
      lastPath = listing.path;
      renderListing(listing);
    } catch (error) {
      if (id !== requestId || !dialog.open) return;
      if (fallBackToStart && path !== null) {
        // The remembered folder may be gone by now.
        void show(null, false);
        return;
      }
      list.querySelector('.browser-loading')?.remove();
      errorText.textContent = error instanceof Error ? error.message : String(error);
    } finally {
      if (id === requestId) dialog.removeAttribute('aria-busy');
    }
  }

  cancelButton.addEventListener('click', () => dialog.close());
  // Also fires for the Escape key.
  dialog.addEventListener('close', () => {
    requestId++;
    settle?.(chosen);
    settle = null;
  });

  return () => {
    if (dialog.open) return Promise.resolve(null);
    chosen = null;
    pathText.textContent = '';
    const loading = note('Lade …');
    loading.classList.add('browser-loading');
    list.replaceChildren(loading);
    dialog.showModal();
    void show(lastPath, true);
    return new Promise((resolve) => {
      settle = resolve;
    });
  };
}
