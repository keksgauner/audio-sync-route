<img src="docs/logo.svg" alt="" width="96" align="right">

# Video Audio Sync Route

Plays several audio tracks at the same time, each on its own speakers or headphones,
and keeps them in sync. A film can run in German on the speakers while someone else
hears it in English on headphones.

![Video Audio Sync Route with a film: the picture above three outputs in German, English and French, and the pool with its audio tracks, here in the remote control in a browser](docs/screenshot.png)

The picture in a window of its own, here from the browser:

![The remote control with a tile in the picture's place, and beside it a second window with only the film's picture](docs/screenshot-window.png)

## At a glance

- Up to eight outputs. Each has its own audio track, device, volume, mute and start offset.
- The film's picture inside the app, or in a window of its own for a projector, in the
  browser too.
- Plays files, network streams and pages of video sites, playlists included (their first video).
- Choose the playback speed, and for videos of sites the resolution, up to 4K and more.
- A pool for everything you play: add files and addresses once, then drag their audio
  tracks onto the outputs. Other devices can upload into it from the browser, if you allow it.
- Remote control in the browser of a phone or another computer. A browser can also
  show the picture, and link to an output and play its sound itself, for example on
  headphones. That works with files and with streams that are not live.
  You decide in the settings whether browsers may control playback.
- For Linux and Windows, on Intel/AMD (x64) and ARM64.
- The interface is in German or English.

## Install

Download the installer for your system from [Releases](../../releases).

| Your system | File ending in |
| --- | --- |
| Windows 10 or 11, Intel or AMD (most PCs) | `_x64-setup.exe` |
| Windows 11 on ARM (Snapdragon) | `_arm64-setup.exe` |
| Debian, Ubuntu, Mint | `_amd64.deb`, on ARM `_arm64.deb` |
| Fedora, openSUSE | `.x86_64.rpm`, on ARM `.aarch64.rpm` |
| Any other Linux | `.AppImage` |

The app plays through [mpv](https://mpv.io):

- Windows: the app says at its first start that mpv is missing. Press "Download" in the
  settings under "Programs" and the app fetches it.
- Linux, `.deb` and `.rpm`: the package installs mpv with it.
- Linux, `.AppImage`: install the `mpv` package of your distribution yourself.

mpv is not part of the installers. If it is missing, the app says so.

There are no 32-bit builds. The `.msi` files hold the same as the setup `.exe` and are
meant for administrators.

### Uninstall

- Windows: remove it under "Apps" in the system settings. The uninstaller offers a tick
  "Delete the application data"; with it, the settings, the cache and
  files uploaded into the pool go as well and nothing of the app is left.
- Linux: remove the package. Packages never touch a home folder, so delete these three
  folders yourself if you want nothing left: `de.keksgauner.audiosyncroute` in
  `~/.config`, in `~/.cache` and in `~/.local/share`. The last one also holds files
  uploaded into the pool.

The app writes nowhere else, apart from the files you save yourself.

## Quick start

1. Press **Open** at the top right and choose:
   - **Open film**: one file with several audio tracks. Each output gets a different language.
   - **Separate files**: several audio files, one per output. A single file goes to a
     free output and leaves the others as they are.
   - **Open stream**: an address on the network or the internet.

   Opening here replaces what is loaded in the outputs. To change one output alone, add
   the file or address to the **Pool** and drag an audio track onto that output, or choose
   it there under "More".
2. For each output pick the audio track and the device. Output 1 starts on the system
   default; the others stay silent until you choose a device. Volumes start at 60 %, so
   there is room to make one output louder than the others.
3. Press the note button to check the device: it plays a short melody and lights up
   green, or red if the device cannot be opened.
4. Press play. All outputs run together.

## What it plays

**Files** — everything mpv reads. The file dialog offers:

- Film: `mkv`, `mp4`, `m4v`, `mov`, `avi`, `webm`, `ts`
- Audio: `mp3`, `m4a`, `aac`, `flac`, `wav`, `ogg`, `opus`, `ac3`, `dts`, `mka`

**Streams** — addresses that start with:

- `http://`, `https://` (for example HLS, ending in `.m3u8`)
- `rtsp://`, `rtsps://`, `rtmp://`, `rtmps://`
- `srt://`, `udp://`, `rtp://`, `mms://`, `mmsh://`

A stream with a picture shows it like a film, live streams included. If it offers
several languages, they appear as audio tracks.

**Video sites** — the address of a page, for example a YouTube video, through
[yt-dlp](https://github.com/yt-dlp/yt-dlp). Of a playlist the first video is played.
yt-dlp is not part of the app: the settings show under "Programs" whether it is there,
and "Download" fetches the newest one. The app fetches the video once for all outputs
and plays it while the rest arrives. Sites change often: if a page stops working, a
newer yt-dlp usually helps.

If something does not work, the log in the settings shows what the app, mpv and yt-dlp
report. "Export log" saves it as a text file, for example for a
[report](CONTRIBUTING.md).

**Not possible** — copy-protected streams (DRM), as the large paid services use them.

## More

- [Features](docs/features.md): everything the app can do, briefly.
- [REST interface](docs/rest-api.md): for scripts and for the remote control.
- [Changelog](CHANGELOG.md)
- [Contributing](CONTRIBUTING.md): report a problem, wish for something, or change the code.

## How it is made

This project is vibe-coded: the code and the documentation are written by an AI coding
assistant, directed and tried out by the maintainer. It has automated tests, but read
the code with that in mind, and please [report](CONTRIBUTING.md) what does not work.

## For developers

```sh
pnpm install
pnpm tauri dev
```

You need Node.js, pnpm, Rust, mpv and the
[Tauri system packages](https://tauri.app/start/prerequisites/).

How the app is built, how it is tested and how a release is made is described in
[docs/architecture.md](docs/architecture.md). See [CONTRIBUTING.md](CONTRIBUTING.md) first.
