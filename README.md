<img src="docs/logo.svg" alt="" width="96" align="right">

# Audio Sync Route

Plays several audio tracks at the same time, each on its own speakers or headphones.
A film can run in German on the speakers while someone else hears it in English on
headphones.

For Linux and Windows. The interface is in German or English; the language is
chosen at the top of the settings (“Sprache / Language”).

![Audio Sync Route with a film: the preview with the picture above three outputs in German, English and French](docs/screenshot.png)

## How it works

1. Press **Open** ("Öffnen") at the top right and choose one of three ways:
   - **Film** ("Film öffnen"): one file with several audio tracks. Each output gets a
     different language.
   - **Separate files** ("Einzelne Dateien"): several audio files, one per output.
     A single file goes to a free output and leaves the others as they are.
   - **Stream** ("Stream öffnen"): an address on the network or the internet, live
     streams included.
2. Pick the audio track (language) and the device for each output. Output 1 starts on the
   system default, the others without sound until you choose a device. The round arrow next
   to the device list reads the devices again, for headphones you have just plugged in.
3. Check with the test melody (the note button) that the device plays: the button
   lights up green, or red if the device cannot be opened. Every output has its own
   short melody, so you can tell them apart.
4. Press play. All outputs run together. The preview above the outputs shows the name
   of what is loaded and, below it, the picture of the film.

## The outputs

- Up to eight outputs at once, each with its own name: type it into the box next to
  the number.
- The bar at the left edge has a plus to add an output, and for each output a handle
  to drag it to another place, a tick and a minus to remove it.
- The tick marks the main track. It sets the clock and shows the picture; the other
  outputs follow it. Tick another output to make that one the main track.
- A start position per output on a timeline, like in a video editor: drag the clip or
  type the offset, in case a device sounds a little early or late, as Bluetooth
  headphones do.
- Waveforms: switched on in the settings, the clips show the waveform of their audio
  track, which helps to line them up.
- Volume and mute per output, and a separate file or stream per output, for languages
  that come as separate files.

## What else it does

- Save and load: the two buttons next to Open save how the outputs are set up (names,
  devices, volume, start positions, sources, main track) to a file ending in `.asproj`
  and load it again later. The audio and film files themselves are not copied.
- A zoom bar above the timeline: plus and minus to zoom, and a strip that shows which
  part is in view and can be dragged.
- The picture can be switched off in the settings.
- Linking a browser: if you allow it in the settings, a phone or laptop that has the
  remote control open can link to an output and play its sound itself, for example on
  headphones. It keeps itself in step with the film; a delay per device evens out late
  headphones, and it has its own volume. Muting the output or changing its volume in the app applies
  to the linked browsers too. Tick "Remote only" ("Nur für Remote") under
  "More" if only the browser should play it; the output shows how many are linked. Works with files, not with streams.
- Remote control: if you switch it on in the settings, the app can be operated from a
  phone or another computer on the same network, in the browser. Address and port can
  be chosen. It is off until you switch it on. A login and encryption (HTTPS)
  are optional; without the login, whoever reaches the address can control playback.

## Streams

Addresses with `http`, `https`, `rtsp`, `rtmp`, `srt`, `udp`, `rtp` and `mms` can be
opened, for example an HLS address ending in `.m3u8`. If the stream offers several
languages, they show up as audio tracks, just like in a film. With `yt-dlp` installed,
pages of many video sites work as well.

Copy-protected streams (DRM), as the large paid services use them, cannot be played.

## Install

The installers are under [Releases](../../releases): `.deb`, `.rpm` and `.AppImage` for
Linux, `.msi` and a setup `.exe` for Windows.

Audio Sync Route needs the player [mpv](https://mpv.io):

- Linux: the `mpv` package. The `.deb` and `.rpm` packages pull it in as a dependency.
- Windows: put `mpv.exe` into the application's folder.

## For developers

```sh
pnpm install
pnpm tauri dev
```

The rest of the documentation is in German:

- [Architecture and tests](docs/architektur.md)
- [REST interface](docs/rest-api.md)
- Guidelines: [code](docs/richtlinien/code.md),
  [documentation](docs/richtlinien/dokumentation.md),
  [file layout](docs/richtlinien/ablage.md)
