// Address and port of the remote control: what the settings offer and accept.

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
    { value: EVERY_ADDRESS, label: 'Alle Netzwerke' },
    ...addresses.map((address) => ({ value: address, label: address })),
    { value: THIS_MACHINE, label: `Nur dieser Rechner (${THIS_MACHINE})` },
  ];
  if (current !== '' && !choices.some((choice) => choice.value === current)) {
    choices.push({ value: current, label: `${current} (nicht vorhanden)` });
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

/** Who can open the address shown, in words. */
export function reachHint(address: string): string {
  return address === THIS_MACHINE || address === '::1'
    ? 'Nur von diesem Rechner aus erreichbar. Ein Klick öffnet die Adresse im Browser.'
    : 'Diese Adresse im Browser eines anderen Geräts im selben Netzwerk öffnen. Ein Klick öffnet sie hier.';
}
