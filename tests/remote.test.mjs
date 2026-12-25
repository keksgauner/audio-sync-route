import test from 'node:test';
import assert from 'node:assert/strict';
import { EVERY_ADDRESS, THIS_MACHINE, addressChoices, isLocalOnly, parsePort, reachHint } from '../src/remote.ts';

test('addressChoices: all networks, each address, this machine', () => {
  assert.deepEqual(
    addressChoices(['192.168.8.225', '10.0.3.4'], EVERY_ADDRESS).map((choice) => choice.value),
    [EVERY_ADDRESS, '192.168.8.225', '10.0.3.4', THIS_MACHINE],
  );
  assert.equal(addressChoices([], EVERY_ADDRESS)[0].label, 'Alle Netzwerke');
});

test('addressChoices: a chosen address that is gone stays, marked', () => {
  const choices = addressChoices(['192.168.8.225'], '192.168.1.5');
  assert.deepEqual(choices.at(-1), { value: '192.168.1.5', label: '192.168.1.5 (nicht vorhanden)' });
  assert.equal(addressChoices(['192.168.8.225'], '192.168.8.225').length, 3, 'a present one is not listed twice');
  assert.equal(addressChoices(['192.168.8.225'], THIS_MACHINE).length, 3);
  assert.equal(addressChoices([], '').length, 2, 'nothing chosen yet');
});

test('parsePort: whole numbers from 1024 to 65535', () => {
  assert.equal(parsePort('7420'), 7420);
  assert.equal(parsePort(' 8080 '), 8080);
  assert.equal(parsePort('1024'), 1024);
  assert.equal(parsePort('65535'), 65535);
  for (const text of ['', '80', '1023', '65536', '700000', '74.2', '-7420', '7420a', 'abc', '1e4']) {
    assert.equal(parsePort(text), null, text);
  }
});

test('reachHint: how to get there from another device; nothing for this machine alone', () => {
  // The choice above already reads "Nur dieser Rechner"; saying it again helps nobody.
  assert.equal(reachHint(THIS_MACHINE), '');
  assert.equal(reachHint('::1'), '');
  assert.match(reachHint('192.168.8.225'), /anderen Geräts/);
  assert.match(reachHint(EVERY_ADDRESS), /anderen Geräts/);
});

test('isLocalOnly: only the own addresses of the machine', () => {
  assert.equal(isLocalOnly(THIS_MACHINE), true);
  assert.equal(isLocalOnly('::1'), true);
  assert.equal(isLocalOnly(EVERY_ADDRESS), false);
  assert.equal(isLocalOnly('192.168.1.5'), false);
});
