// Address and port of the remote control: what the settings offer and accept.

import { t } from './i18n.ts';

/** Stands for all addresses of the machine. */
export const EVERY_ADDRESS = '0.0.0.0';
/** Reachable from the machine itself only. */
export const THIS_MACHINE = '127.0.0.1';
/** Lower ports need special rights on Linux. */
export const MIN_PORT = 1024;
export const MAX_PORT = 65535;

export interface AddressChoice {
  value: string;
  label: string;
}

/**
 * The addresses to choose from: all networks, each address of the machine,
 * the machine alone. A chosen address the machine no longer has (another
 * network, a pulled cable) stays in the list, marked as missing.
 */
export function addressChoices(addresses: readonly string[], current: string): AddressChoice[] {
  const choices: AddressChoice[] = [
    { value: EVERY_ADDRESS, label: t('allNetworks') },
    ...addresses.map((address) => ({ value: address, label: address })),
    { value: THIS_MACHINE, label: t('thisMachine', { address: THIS_MACHINE }) },
  ];
  if (current !== '' && !choices.some((choice) => choice.value === current)) {
    choices.push({ value: current, label: t('addressMissing', { address: current }) });
  }
  return choices;
}

/** The port a text field holds, or null if it is none the remote control can use. */
export function parsePort(text: string): number | null {
  const trimmed = text.trim();
  if (!/^\d{1,5}$/.test(trimmed)) return null;
  const port = Number(trimmed);
  return port >= MIN_PORT && port <= MAX_PORT ? port : null;
}

/** True if only the machine itself can open the address. */
export function isLocalOnly(address: string): boolean {
  return address === THIS_MACHINE || address === '::1';
}

/**
 * How to get to the address shown from another device. Nothing for an address
 * of the machine alone: the choice above already says so.
 */
export function reachHint(address: string): string {
  return isLocalOnly(address) ? '' : t('reachNetwork');
}
