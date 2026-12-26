<img src="docs/logo.svg" alt="" width="96" align="right">

# Video Audio Sync Route

Plays several audio tracks at the same time, each on its own speakers or headphones,
and keeps them in sync. A film can run in German on the speakers while someone else
hears it in English on headphones.

![Video Audio Sync Route with a film: the picture above three outputs in German, English and French, and the pool with its audio tracks, here in the remote control in a browser](docs/screenshot.png)

- **Up to eight outputs**, each with its own audio track, device, volume and start offset
- **Files, streams, radio and video sites** such as YouTube, gathered in a pool with a queue
- **The picture** in the app, in windows of its own for projectors, or in a browser
- **Remote control** in the browser of a phone, which can also play the sound itself
- **Linux and Windows**, x64 and ARM64, in German or English

[All features](docs/features.md) · [Changelog](CHANGELOG.md) · [REST interface](docs/rest-api.md)

## Install

Download the file for your system from [Releases](../../releases).

| Your system | File ending in |
| --- | --- |
| Windows 10 or 11, Intel or AMD (most PCs) | `_x64-setup.exe` |
| Windows 11 on ARM (Snapdragon) | `_arm64-setup.exe` |
| Debian, Ubuntu, Mint | `_amd64.deb`, on ARM `_arm64.deb` |
| Fedora, openSUSE | `.x86_64.rpm`, on ARM `.aarch64.rpm` |
| Any other Linux | `.AppImage` |

> [!IMPORTANT]
> The app plays through [mpv](https://mpv.io), which is not part of the download.
> Windows: press "Download" in the settings under "Programs". Linux: the `.deb` and
> `.rpm` install it; with the `.AppImage`, install the package `mpv` yourself.

<details>
<summary>Uninstall</summary>

- **Windows:** under "Apps" in the system settings. Tick "Delete the application data" to
  remove settings, cache and uploaded files as well.
- **Linux:** remove the package. What is left are the folders `de.keksgauner.syncroute`
  in `~/.config`, `~/.cache` and `~/.local/share`; the last one holds uploaded files.

</details>

## Quick start

1. Press **Add** in the **Pool** and choose files, addresses or a film. While nothing is
   loaded, it plays right away.
2. Pick the audio track and the device for each output. The note button plays a test tone.
3. Press play. All outputs run together.

![The remote control with a tile in the picture's place, and beside it a second window with only the film's picture](docs/screenshot-window.png)

## What it plays

| | |
| --- | --- |
| **Files** | everything mpv reads, such as `mkv`, `mp4`, `webm`, `mp3`, `flac` |
| **Streams** | `http(s)`, `rtsp`, `rtmp`, `srt`, `udp`, `rtp`, `mms`, live or not |
| **Video sites** | the page's address, with [yt-dlp](https://github.com/yt-dlp/yt-dlp) from the settings under "Programs" |

> [!TIP]
> A video site stopped working? Update yt-dlp in the settings. The log there tells more.

> [!WARNING]
> **Not possible:** copy-protected content (DRM), such as Netflix or Spotify. The app does
> not get around the protection. As an experiment, it can offer to open such pages in the browser.

## Development

```sh
pnpm install
pnpm tauri dev
```

This needs Node.js, pnpm, Rust, mpv and the
[Tauri system packages](https://tauri.app/start/prerequisites/). Start with
[Contributing](CONTRIBUTING.md) and the [architecture](docs/architecture.md).

> [!NOTE]
> This project is vibe-coded: an AI coding assistant writes the code and the documentation,
> directed and tried out by the maintainer. Please [report](CONTRIBUTING.md) what does not work.
