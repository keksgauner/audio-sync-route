import test from 'node:test';
import assert from 'node:assert/strict';
import {
  channelLabel,
  deviceLabel,
  deviceOptions,
  foldedSummary,
  formatMs,
  formatTime,
  knownDeviceNames,
  languageName,
  timeReadout,
  trackLabel,
  visibleDevices,
} from '../src/format.ts';

const AUTO = { name: 'auto', description: 'Autoselect device', preferred: true };
const SPEAKERS = { name: 'pipewire/alsa_output.pci.analog-stereo', description: 'Lautsprecher', preferred: true };
const HEADSET = { name: 'pipewire/bluez_output.headset', description: 'Kopfhörer', preferred: true };
const RAW = { name: 'alsa/hw:0,3', description: 'HDMI 0', preferred: false };
const UNNAMED = { name: 'alsa/null', description: '', preferred: false };
const DEVICES = [AUTO, SPEAKERS, HEADSET, RAW, UNNAMED];

function track(fields) {
  return { id: 1, lang: null, title: null, codec: null, channels: null, ...fields };
}

test('formatTime: minutes and seconds below one hour', () => {
  assert.equal(formatTime(0), '0:00');
  assert.equal(formatTime(5), '0:05');
  assert.equal(formatTime(65), '1:05');
  assert.equal(formatTime(3599), '59:59');
});

test('formatTime: hours from one hour on', () => {
  assert.equal(formatTime(3600), '1:00:00');
  assert.equal(formatTime(3661), '1:01:01');
  assert.equal(formatTime(2 * 3600 + 5 * 60 + 9), '2:05:09');
  assert.equal(formatTime(36000), '10:00:00');
});

test('formatTime: fractions are cut off, never rounded up', () => {
  assert.equal(formatTime(59.99), '0:59');
  assert.equal(formatTime(3599.9), '59:59');
});

test('formatTime: negative and invalid values show as zero', () => {
  assert.equal(formatTime(-3), '0:00');
  assert.equal(formatTime(Number.NaN), '0:00');
  assert.equal(formatTime(Number.POSITIVE_INFINITY), '0:00');
});

test('languageName: two- and three-letter codes', () => {
  assert.equal(languageName('de'), 'Deutsch');
  assert.equal(languageName('deu'), 'Deutsch');
  assert.equal(languageName('eng'), 'Englisch');
  assert.equal(languageName('jpn'), 'Japanisch');
  assert.equal(languageName('ENG'), 'Englisch');
  assert.equal(languageName(' fra '), 'Französisch');
});

test('languageName: bibliographic ISO 639-2 codes', () => {
  const expected = {
    ger: 'de', fre: 'fr', chi: 'zh', cze: 'cs', dut: 'nl', gre: 'el', ice: 'is',
    mac: 'mk', per: 'fa', rum: 'ro', slo: 'sk', wel: 'cy', alb: 'sq', arm: 'hy',
    baq: 'eu', bur: 'my', geo: 'ka', may: 'ms', tib: 'bo',
  };
  for (const [code, short] of Object.entries(expected)) {
    const name = languageName(code);
    assert.notEqual(name, null, code);
    assert.equal(name, languageName(short), code);
  }
  assert.equal(languageName('ger'), 'Deutsch');
  assert.equal(languageName('fre'), 'Französisch');
  assert.equal(languageName('chi'), 'Chinesisch');
  assert.equal(languageName('dut'), 'Niederländisch');
});

test('languageName: unknown, undetermined and malformed codes give null', () => {
  assert.equal(languageName(null), null);
  assert.equal(languageName(undefined), null);
  assert.equal(languageName(''), null);
  assert.equal(languageName('   '), null);
  assert.equal(languageName('und'), null);
  assert.equal(languageName('UND'), null);
  // Well-formed but not assigned to any language.
  assert.equal(languageName('qqq'), null);
  // Not a language tag at all: Intl throws for these.
  assert.equal(languageName('not a language'), null);
  assert.equal(languageName('123456789'), null);
});

test('channelLabel', () => {
  assert.equal(channelLabel(1), 'Mono');
  assert.equal(channelLabel(2), 'Stereo');
  assert.equal(channelLabel(6), '5.1');
  assert.equal(channelLabel(8), '7.1');
  assert.equal(channelLabel(3), '3 Kanäle');
  assert.equal(channelLabel(4), '4 Kanäle');
  assert.equal(channelLabel(null), null);
  assert.equal(channelLabel(0), null);
});

test('trackLabel: title that only repeats the language is left out', () => {
  assert.equal(trackLabel(track({ lang: 'deu', title: 'Deutsch', codec: 'aac', channels: 2 }), 0), 'Deutsch · AAC · Stereo');
  assert.equal(trackLabel(track({ lang: 'ger', title: 'German', codec: 'dts', channels: 6 }), 0), 'Deutsch · DTS · 5.1');
  assert.equal(trackLabel(track({ lang: 'eng', title: 'english', codec: 'ac3', channels: 2 }), 1), 'Englisch · AC3 · Stereo');
  assert.equal(trackLabel(track({ lang: 'fre', title: 'Français', codec: 'ac3', channels: 6 }), 2), 'Französisch · AC3 · 5.1');
});

test('trackLabel: title that adds something is kept', () => {
  assert.equal(
    trackLabel(track({ lang: 'eng', title: "Director's Commentary", codec: 'ac3', channels: 6 }), 1),
    "Englisch · Director's Commentary · AC3 · 5.1",
  );
});

test('trackLabel: without language the title leads, without both the position', () => {
  assert.equal(trackLabel(track({ title: 'Kommentar', codec: 'opus', channels: 1 }), 0), 'Kommentar · OPUS · Mono');
  assert.equal(trackLabel(track({ lang: 'und', title: 'Musik', codec: 'flac', channels: 2 }), 0), 'Musik · FLAC · Stereo');
  assert.equal(trackLabel(track({}), 1), 'Spur 2');
  assert.equal(trackLabel(track({ lang: 'und', title: '  ' }), 0), 'Spur 1');
  assert.equal(trackLabel(track({ codec: 'mp3', channels: 2 }), 0), 'Spur 1 · MP3 · Stereo');
});

test('trackLabel: missing codec or channel count is skipped', () => {
  assert.equal(trackLabel(track({ lang: 'deu', channels: 8 }), 0), 'Deutsch · 7.1');
  assert.equal(trackLabel(track({ lang: 'deu', codec: 'eac3' }), 0), 'Deutsch · EAC3');
  assert.equal(trackLabel(track({ lang: 'deu', codec: 'aac', channels: 3 }), 0), 'Deutsch · AAC · 3 Kanäle');
});

test('deviceLabel', () => {
  assert.equal(deviceLabel(AUTO), 'Systemstandard');
  assert.equal(deviceLabel({ name: 'auto', description: '', preferred: true }), 'Systemstandard');
  assert.equal(deviceLabel(SPEAKERS), 'Lautsprecher');
  assert.equal(deviceLabel(UNNAMED), 'alsa/null');
});

test('visibleDevices: preferred devices only', () => {
  assert.deepEqual(visibleDevices(DEVICES, []), [AUTO, SPEAKERS, HEADSET]);
  assert.deepEqual(visibleDevices([], ['auto']), []);
});

test('visibleDevices: a selected device stays visible, for any number of outputs', () => {
  assert.deepEqual(visibleDevices(DEVICES, ['auto', RAW.name]), [AUTO, SPEAKERS, HEADSET, RAW]);
  assert.deepEqual(visibleDevices(DEVICES, ['auto', SPEAKERS.name, RAW.name, UNNAMED.name, 'auto']), DEVICES);
});

test('deviceOptions: system default first, labels without technical names', () => {
  assert.deepEqual(deviceOptions(DEVICES, ['auto', 'auto'], 'auto'), [
    { value: 'auto', label: 'Systemstandard' },
    { value: SPEAKERS.name, label: 'Lautsprecher' },
    { value: HEADSET.name, label: 'Kopfhörer' },
  ]);
});

test('deviceOptions: system default is offered even if the backend does not list it', () => {
  assert.deepEqual(deviceOptions([SPEAKERS], [SPEAKERS.name, SPEAKERS.name], SPEAKERS.name), [
    { value: 'auto', label: 'Systemstandard' },
    { value: SPEAKERS.name, label: 'Lautsprecher' },
  ]);
  assert.deepEqual(deviceOptions([], ['auto', 'auto'], 'auto'), [{ value: 'auto', label: 'Systemstandard' }]);
});

test('deviceOptions: a device selected on another output is offered too', () => {
  assert.deepEqual(
    deviceOptions(DEVICES, ['auto', SPEAKERS.name, RAW.name, UNNAMED.name], 'auto').map((option) => option.label),
    ['Systemstandard', 'Lautsprecher', 'Kopfhörer', 'HDMI 0', 'alsa/null'],
  );
});

test('deviceOptions: a device that vanished keeps an option while it is selected', () => {
  const options = deviceOptions([AUTO, SPEAKERS], ['usb/gone', 'auto'], 'usb/gone');
  assert.deepEqual(options.at(-1), { value: 'usb/gone', label: 'usb/gone (nicht verfügbar)' });
  assert.equal(options.length, 3);
});

test('formatMs: German decimal comma, at most one decimal', () => {
  assert.equal(formatMs(0), '0 ms');
  assert.equal(formatMs(0.4), '0,4 ms');
  assert.equal(formatMs(12), '12 ms');
  assert.equal(formatMs(12.34), '12,3 ms');
  assert.equal(formatMs(12.36), '12,4 ms');
  assert.equal(formatMs(-7.5), '-7,5 ms');
  assert.equal(formatMs(1234.5), '1.234,5 ms');
});

test('formatMs: values that round to zero have no sign', () => {
  assert.equal(formatMs(-0.01), '0 ms');
  assert.equal(formatMs(-0), '0 ms');
});

test('foldedSummary: only a volume that is not at its default', () => {
  assert.equal(foldedSummary(100), '');
  assert.equal(foldedSummary(99.6), '');
  assert.equal(foldedSummary(60), '60 %');
  assert.equal(foldedSummary(59.5), '60 %');
  assert.equal(foldedSummary(0), '0 %');
});

test('timeReadout: position and length, for a live stream the position alone', () => {
  assert.equal(timeReadout(754, 6843.2, false), '12:34 / 1:54:03');
  assert.equal(timeReadout(0, 0, false), '0:00 / 0:00');
  assert.equal(timeReadout(754, 760, true), '12:34');
  assert.equal(timeReadout(3700, 3705, true), '1:01:40');
});

test('knownDeviceNames: preferred devices by their readable name, without the system default', () => {
  const devices = [
    { name: 'auto', description: 'Autoselect device', preferred: true },
    { name: 'pipewire/a', description: 'Kopfhörer', preferred: true },
    { name: 'alsa/hdmi', description: 'HDMI 0', preferred: false },
    { name: 'pipewire/b', description: '  ', preferred: true },
  ];
  assert.deepEqual(knownDeviceNames(devices), ['Kopfhörer', 'pipewire/b']);
  assert.deepEqual(knownDeviceNames([]), []);
});
