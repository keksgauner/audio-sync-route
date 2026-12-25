// Pure logic for opening sources: ordering picked files, reading stream
// addresses, and planning which outputs to add, remove and load. No DOM and
// no Tauri imports, so Node can run this file directly in the tests.

import { t } from './i18n.ts';

/** The backend never has fewer outputs than this. */
export const MIN_OUTPUTS = 2;
/** The backend refuses to add more outputs than this. */
export const MAX_OUTPUTS = 8;

/** Last part of a path, for both `/` and `\`. Only used for sorting, never shown. */
export function fileNameOf(path: string): string {
  const trimmed = path.replace(/[/\\]+$/, '');
  return trimmed.slice(Math.max(trimmed.lastIndexOf('/'), trimmed.lastIndexOf('\\')) + 1);
}

const collator = new Intl.Collator('de', { numeric: true, sensitivity: 'base' });

/** Order of two names as a person expects it: "Teil 2" before "Teil 10", case ignored. */
export function compareNames(a: string, b: string): number {
  return collator.compare(a, b) || (a < b ? -1 : a > b ? 1 : 0);
}

/** Sorts paths by their file name; equal names keep a fixed order by their full path. */
export function sortByFileName(paths: string[]): string[] {
  return [...paths].sort((a, b) => compareNames(fileNameOf(a), fileNameOf(b)) || compareNames(a, b));
}

/** Keeps the first `max` sources and tells how many were left out. */
export function limitSources(sources: string[], max: number = MAX_OUTPUTS): { sources: string[]; dropped: number } {
  return { sources: sources.slice(0, max), dropped: Math.max(0, sources.length - max) };
}

/** A protocol, `://`, and something behind it, without blanks. */
export function isStreamAddress(text: string): boolean {
  return /^[a-z][a-z0-9+.-]*:\/\/\S+$/i.test(text);
}

export interface ParsedAddresses {
  /** The usable addresses, trimmed, in the order they were entered. */
  addresses: string[];
  /** Line numbers (counted from 1, empty lines included) that hold no stream address. */
  invalidLines: number[];
}

/** Reads one address per line. Blank lines are ignored. */
export function parseAddresses(text: string): ParsedAddresses {
  const addresses: string[] = [];
  const invalidLines: number[] = [];
  text.split(/\r?\n/).forEach((raw, index) => {
    const line = raw.trim();
    if (line === '') return;
    if (isStreamAddress(line)) addresses.push(line);
    else invalidLines.push(index + 1);
  });
  return { addresses, invalidLines };
}

export interface OutputPlan {
  /** Indexes of the outputs to remove, in the order to remove them: from the end, never the main one. */
  remove: number[];
  /** Number of outputs to append. */
  add: number;
}

/**
 * How to get from `outputs` outputs to one per source. A single source plays
 * on all outputs there are, so nothing changes then. There are never fewer
 * than two outputs and never more than eight. The main output, at `master`,
 * always stays.
 */
export function planOutputs(outputs: number, sources: number, master = 0): OutputPlan {
  if (sources <= 1) return { remove: [], add: 0 };
  const target = Math.min(Math.max(sources, MIN_OUTPUTS), MAX_OUTPUTS);
  const remove: number[] = [];
  for (let index = outputs - 1; index >= 0 && remove.length < outputs - target; index--) {
    if (index !== master) remove.push(index);
  }
  return { remove, add: Math.max(0, target - outputs) };
}

export interface LoadStep {
  slot: number;
  source: string;
}

/**
 * Which source goes to which output, in the order to load them. One source
 * goes to every output, the main one (at `master`) first, so it gets the
 * track the file prefers. Several go to one output each.
 */
export function planLoads(outputs: number, sources: string[], master = 0): LoadStep[] {
  if (sources.length !== 1) return sources.slice(0, outputs).map((source, slot) => ({ slot, source }));
  const steps = Array.from({ length: outputs }, (_, slot) => ({ slot, source: sources[0] }));
  return [...steps.filter((step) => step.slot === master), ...steps.filter((step) => step.slot !== master)];
}

/** "Lade Ausgabe 2 von 3 …"; `step` counts from 0. */
export function progressText(step: number, total: number): string {
  return total > 1 ? t('loadingStep', { step: step + 1, total }) : t('loading');
}

/** Banner text after more sources were chosen than there can be outputs. */
export function droppedText(dropped: number, max: number = MAX_OUTPUTS): string {
  return dropped === 1 ? t('droppedOne', { max }) : t('droppedMany', { max, count: dropped });
}

/**
 * Where a single file goes: the main output if it is empty, because nothing
 * plays without it, or else the first empty one. `null` if all are in use.
 */
export function freeOutput(loaded: readonly boolean[], main: number): number | null {
  if (loaded[main] === false) return main;
  const index = loaded.indexOf(false);
  return index === -1 ? null : index;
}
