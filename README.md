<img src="docs/logo.svg" alt="" width="96" align="right">

# AudioRoute

Plays several audio tracks at the same time, each on its own speakers or headphones.
A film can run in German on the speakers while someone else hears it in English on
headphones.

For Linux and Windows. The app's interface is in German.

![AudioRoute with a film: the picture above three outputs in German, English and French](docs/screenshot.png)

## How it works

1. Press **Open** ("Öffnen") at the top right and choose one of three ways:
   - **Film** ("Film öffnen"): one file with several audio tracks. Each output gets a
     different language.
   - **Separate files** ("Einzelne Dateien"): several audio files, one per output.
   - **Stream** ("Stream öffnen"): an address on the network or the internet, live
     streams included.
2. Pick the audio track (language) and the device for each output.
3. Check with the test melody (the note button) that the device plays. Every output has
   its own short melody, so you can tell them apart.
4. Press play. All outputs run together, and the picture appears in a box above the
   outputs. It can be switched off in the settings.

## What else it does

- Up to eight outputs at once. The bar at the left edge has a plus to add one, and for
  each output a minus to remove it and a handle to drag it to another place.
- An offset per output, in case a device sounds a little early or late, as Bluetooth
  headphones do.
- A start position per output on a timeline, like in a video editor.
- A zoom bar above the timeline: plus and minus to zoom, and a strip that shows which
  part is in view and can be dragged.
- Volume and mute per output.
- A separate file per output, for languages that come as separate files.
- Remote control: if you switch it on, the app can be operated from a phone or another
  computer on the same network, in the browser.

## Streams

Addresses with `http`, `https`, `rtsp`, `rtmp`, `srt`, `udp`, `rtp` and `mms` can be
opened, for example an HLS address ending in `.m3u8`. If the stream offers several
languages, they show up as audio tracks, just like in a film. With `yt-dlp` installed,
pages of many video sites work as well.

Copy-protected streams (DRM), as the large paid services use them, cannot be played.

## Install

There is no release yet. Once the first one is out, the installers will be under
[Releases](../../releases): `.deb`, `.rpm` and `.AppImage` for Linux, `.msi` and a setup
`.exe` for Windows.

AudioRoute needs the player [mpv](https://mpv.io):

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
