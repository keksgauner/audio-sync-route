// The log in the settings of the window: what happened, newest last, and its export.

import * as backend from './backend.ts';
import { locale, t } from './i18n.ts';
import type { LogEntry } from './types.ts';

const POLL_MS = 1000;
/** As many entries as the app keeps in memory. */
const MAX_ROWS = 1000;
/** This close to the end the list keeps scrolling along, in pixels. */
const AT_END_PX = 24;

export interface LogView {
  /** Reads along while the settings are open. */
  setVisible(visible: boolean): void;
}

function row(entry: LogEntry): HTMLLIElement {
  const item = document.createElement('li');
  item.className = `log-${entry.level}`;
  const time = document.createElement('time');
  const at = new Date(entry.time);
  time.dateTime = at.toISOString();
  time.textContent = at.toLocaleTimeString(locale());
  const area = document.createElement('span');
  area.className = 'log-area';
  area.textContent = entry.area;
  const text = document.createElement('span');
  text.className = 'log-text';
  text.textContent = entry.text;
  item.append(time, area, text);
  return item;
}

export function createLogView(section: HTMLElement): LogView {
  const find = <T extends HTMLElement>(selector: string): T => {
    const el = section.querySelector<T>(selector);
    if (!el) throw new Error(`missing element: ${selector}`);
    return el;
  };
  const list = find<HTMLOListElement>('#log-list');
  const problems = find<HTMLInputElement>('#log-problems');
  const exportButton = find<HTMLButtonElement>('#log-export');
  const status = find('#log-status');
  let last = 0;
  let timer: number | undefined;
  let reading = false;

  async function read(): Promise<void> {
    if (reading) return;
    reading = true;
    try {
      const entries = await backend.getLog(last);
      if (entries.length === 0) return;
      last = entries[entries.length - 1].id;
      const atEnd = list.scrollHeight - list.scrollTop - list.clientHeight < AT_END_PX;
      list.append(...entries.map(row));
      while (list.childElementCount > MAX_ROWS) list.firstElementChild?.remove();
      if (atEnd) list.scrollTop = list.scrollHeight;
    } catch {
      // Read again with the next round.
    } finally {
      reading = false;
    }
  }

  problems.addEventListener('change', () => {
    list.classList.toggle('problems-only', problems.checked);
    list.scrollTop = list.scrollHeight;
  });

  async function exportLog(): Promise<void> {
    exportButton.disabled = true;
    status.textContent = '';
    try {
      const path = await backend.pickLogToSave();
      if (path !== null) status.textContent = t('logExported', { path: await backend.exportLog(path) });
    } catch (error) {
      status.textContent = error instanceof Error ? error.message : String(error);
    } finally {
      exportButton.disabled = false;
    }
  }
  exportButton.addEventListener('click', () => void exportLog());

  return {
    setVisible(visible) {
      window.clearInterval(timer);
      if (!visible) return;
      timer = window.setInterval(() => void read(), POLL_MS);
      void read();
    },
  };
}
