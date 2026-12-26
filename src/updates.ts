// What the window says about a newer version of the app.

import { t } from './i18n.ts';
import type { ToolNews, Update } from './types.ts';

export interface UpdateView {
  /** What the last look found, if one worked. */
  update: Update | null;
  looking: boolean;
  /** Why the last look or installation failed; empty if it did not. */
  error: string;
  /** Percent of the installer that is there, while one is being fetched. */
  progress: number | null;
}

export interface UpdateTexts {
  /** Next to "Look now" in the settings. */
  status: string;
  /** In the notice above everything; empty if there is nothing to tell. */
  notice: string;
}

/** A failure counts more than what was found before, or nobody would hear of it. */
export function updateTexts({ update, looking, error, progress }: UpdateView): UpdateTexts {
  if (update !== null && progress !== null) {
    const text = t(progress < 100 ? 'updateLoading' : 'updateInstalling', { version: update.latest, percent: progress });
    return { status: text, notice: text };
  }
  const there = update?.newer === true ? t(update.preview ? 'updateTherePreview' : 'updateThere', { version: update.latest }) : '';
  const notice = error !== '' ? error : there;
  if (looking) return { status: t('updateLooking'), notice };
  if (error !== '') return { status: error, notice };
  // Ahead of the newest release, as before a release is published, the running version is the newest.
  if (update !== null) return { status: there !== '' ? there : t('updateNone', { version: update.current }), notice };
  return { status: t('updateNotLooked'), notice };
}

/**
 * What is said next to "Look now" of a program. `kind`: `app` if the app fetches
 * it and it has versions, `build` for mpv's builds for Windows, which are named
 * after their day, `package` if the system's package manager brings it.
 */
export function toolNewsText(news: ToolNews | null | undefined, looking: boolean, kind: 'app' | 'build' | 'package'): string {
  if (looking) return t('updateLooking');
  // Not looked yet, or nothing can be told about this one.
  if (news === null || news === undefined) return '';
  if (!news.newer) return t('toolNewest');
  return t(kind === 'build' ? 'toolNewerBuild' : kind === 'package' ? 'toolNewerPackage' : 'updateThere', { version: news.latest });
}
