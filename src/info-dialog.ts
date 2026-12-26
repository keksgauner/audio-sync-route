// The window that tells what is known of an entry of the pool.

import { bitrateLabel, formatTime, fpsLabel, sizeLabel, trackLabel, trackQuality, videoCodecLabel } from './format.ts';
import { gainLabel } from './gain.ts';
import { t } from './i18n.ts';
import { playedRange } from './pool.ts';
import type { PoolItem } from './types.ts';

export interface InfoDialog {
  open(item: PoolItem): void;
  /** Keeps what is shown up to date; closes once the entry is gone. */
  update(items: readonly PoolItem[]): void;
}

/** What is known of an entry. */
function facts(item: PoolItem): HTMLDListElement {
  const dl = document.createElement('dl');
  dl.className = 'pool-facts';
  const add = (name: string, value: string | HTMLElement): void => {
    const dt = document.createElement('dt');
    dt.textContent = name;
    const dd = document.createElement('dd');
    dd.append(value);
    dl.append(dt, dd);
  };
  add(t(item.isStream ? 'poolFactAddress' : 'poolFactFile'), item.path);
  if (item.uploaded) add(t('poolFactOrigin'), t('poolFactUploaded'));
  if (item.duration !== null && item.duration > 0) {
    add(t('poolFactLength'), formatTime(item.duration));
    if (item.clipStart !== null || item.clipEnd !== null) add(t('poolFactCut'), playedRange(item));
  }
  if (item.gain !== 0) add(t('poolFactGain'), gainLabel(item.gain));
  if (item.fileSize !== null && item.fileSize > 0) {
    add(t('poolFactSize'), sizeLabel(item.fileSize));
    if (item.duration !== null && item.duration > 0) {
      add(t('poolFactBitrate'), t('poolFactAverage', { rate: bitrateLabel((item.fileSize * 8) / item.duration) }));
    }
  }
  if (item.status === 'ready') {
    const { picture } = item;
    if (picture === null) add(t('poolFactPicture'), t(item.hasVideo ? 'yes' : 'no'));
    else {
      if (picture.width !== null && picture.height !== null) add(t('poolFactResolution'), `${picture.width} × ${picture.height}`);
      if (picture.fps !== null && picture.fps > 0) add(t('poolFactFps'), t('poolFactFpsValue', { fps: fpsLabel(picture.fps) }));
      if (picture.codec !== null) add(t('poolFactCodec'), videoCodecLabel(picture.codec));
    }
    const tracks = document.createElement('div');
    item.tracks.forEach((track, index) => {
      const line = document.createElement('div');
      line.textContent = [trackLabel(track, index), trackQuality(track)].filter((part) => part !== '').join(' · ');
      tracks.append(line);
    });
    if (item.tracks.length > 0) add(t('poolFactTracks'), tracks);
  }
  if (item.fetched !== null) {
    add(t('poolFactDownload'), item.fetched >= 100 ? t('poolFetched') : t('poolFetching', { percent: item.fetched }));
  }
  return dl;
}

export function createInfoDialog(dialog: HTMLDialogElement): InfoDialog {
  const find = (selector: string): HTMLElement => {
    const el = dialog.querySelector<HTMLElement>(selector);
    if (el === null) throw new Error(`${selector} is missing`);
    return el;
  };
  const name = find('.info-name');
  const body = find('.info-body');
  let shown: number | null = null;
  let signature = '';

  function show(item: PoolItem): void {
    const next = JSON.stringify(item);
    if (next === signature) return;
    signature = next;
    name.textContent = item.fileName;
    body.replaceChildren(facts(item));
  }

  find('.info-close').addEventListener('click', () => dialog.close());
  // Beside the window: a click there closes it.
  dialog.addEventListener('click', (event) => {
    if (event.target !== dialog) return;
    const box = dialog.getBoundingClientRect();
    if (event.clientX < box.left || event.clientX > box.right || event.clientY < box.top || event.clientY > box.bottom) dialog.close();
  });
  dialog.addEventListener('close', () => {
    shown = null;
  });

  return {
    open(item) {
      shown = item.id;
      signature = '';
      show(item);
      dialog.showModal();
    },
    update(items) {
      if (shown === null) return;
      const item = items.find((entry) => entry.id === shown);
      if (item === undefined) dialog.close();
      else show(item);
    },
  };
}
