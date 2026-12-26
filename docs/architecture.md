# Architecture

How the app is put together and why. Details stand as comments in the code.

```mermaid
flowchart TD
    window["App window<br>(src/)"] -- "Tauri commands<br>commands.rs" --> player
    browser["Browser, same page<br>(src/)"] -- "REST<br>http.rs" --> player
    player["player.rs"] -- JSON IPC --> main["mpv, main output<br>picture + track"]
    player -- JSON IPC --> second["mpv, output 2<br>track only"]
    player -- JSON IPC --> further["mpv, output 3 …<br>track only"]
    main --> d1([Device 1])
    second --> d2([Device 2])
    further --> d3([Device 3])
```

- **One mpv per output**, because one mpv serves only one device.
- **The main output sets the pace** and shows the picture. The others follow it. Making
  another output the main one restarts both, because only the main one has a picture.
- **The interface holds no state.** It asks for the state four times a second and sends
  commands. Window and browser reach the same functions of `Player`.

## Staying in sync

```mermaid
flowchart LR
    tick["every 100 ms"] --> compare["compare the audio clock<br>(audio-pts) with<br>the main output's"]
    compare -- "up to 0.25 s off" --> speed["change the speed<br>by up to 20 %"]
    compare -- "more" --> seek["seek"]
```

`sync.rs` decides, `player.rs` acts. Small errors are corrected inaudibly, below 25 ms by
less than 5 %. An output's offset only shifts its target. The speed the user chooses
applies to all, and the corrections come on top; what is live always plays at 1.

An output is given up only if its mpv has ended or left eight commands in a row unanswered.

## Where sources come from

```mermaid
flowchart TD
    source["Source<br>source.rs"] --> kind{What is it?}
    kind -- file --> mpv["every output opens it"]
    kind -- "address of a service<br>known for DRM" --> drm["turned away"]
    kind -- "http(s)" --> ytdlp{"yt-dlp:<br>a video with an end?"}
    ytdlp -- yes --> fetch["fetched once into the cache<br>downloads.rs"]
    fetch -- "while it still grows" --> mpv
    ytdlp -- "no: live, radio, unknown" --> direct["each output with<br>its own connection"]
    kind -- "rtsp, srt, udp …" --> direct
```

- `source.rs` allows network protocols only. mpv's own, such as `edl://`, stay blocked,
  because an address can come from another computer.
- **Fetched videos:** sites refuse many requests for the same video, so yt-dlp is asked
  once. Picture and each language are files of their own, which mpv reads from a small
  server on `127.0.0.1` while they arrive. Those in the
  pool are always kept, of the others the ones used last (ten unless set otherwise), for a week.
  In another resolution the picture is fetched while the old one plays on.
- **Streams:** mpv leaves their timestamps unchanged (`--rebase-start-time=no`), so that
  outputs that joined at different moments still mean the same time. A stream whose length
  keeps growing is live. Only its last stretch is kept, in memory.
- **A radio station** looks to yt-dlp like a file without a length. Such an address is
  never fetched, because that would not end.
- **The pool** (`pool.rs`) lists each source once and reads its tracks before an output
  plays it. Only files sent by a browser are ever deleted from the disk.
- **The queue** is a list of pool ids in `player.rs`. At the end of the main output the
  next one is loaded there and on the outputs that played the same source; so does the
  thread that keeps time when the user skips.
- **What broke off** stays in the pool with its error. A fetched video tells by its job, a
  stream mpv reads itself by ending well before its end. `Player::retry` opens it anew.

## The picture

| Where | How |
| --- | --- |
| In the app | mpv draws into a small window that lies exactly over the field `#picture` (`picture.rs`, `picture_windows.rs`). It covers the page, so it goes while a menu or dialog needs the room. |
| Detached | The same window moves into one of its own, without interruption. Controls: GTK in `picture_window.rs`, on Windows the page `controls.html`. |
| Further windows, up to four | An mpv of its own without sound that follows the main output by `time-pos`. `mpv/picture.lua` draws the controls and reports to the app, which acts for all outputs. The windows stay when another film is loaded. |
| In the browser | A silent video element that steers itself by `/api/clock` (`browser-picture.ts`). Nothing is converted, so it shows only what the browser can decode. |
| Browser windows, up to four | The page `picture.html`. It finds the page that opened it over a `BroadcastChannel` (`picture-link.ts`) and goes on without it. |

Where there is no picture, `idle-picture.ts` draws an animation.

> [!NOTE]
> On Linux the picture inside the app needs X11. On a Wayland desktop the app therefore
> runs through XWayland; without it, mpv opens a window of its own.

## A browser that plays the sound

```mermaid
sequenceDiagram
    participant B as Browser
    participant A as App
    B->>A: sound of output 2?
    A->>A: mpv writes the track into a WAV file
    B->>A: GET the file, from its first second on
    loop twice a second
        B->>A: GET /api/clock
        A-->>B: position, speed
        B->>B: speed up to 3 % off, or seek
    end
```

`listen.rs` writes, `growing.rs` hands out what is there, `src/listen.ts` steers. The app
knows the length from the film and puts the WAV header in front itself. The browser cannot
measure how late its sound arrives, so there is a delay to set per device. Not for live streams.

## Remote control and safety

- Off until switched on, then with HTTPS and all permissions, without a login; set only in the
  app's window.
- `tls.rs` holds the port and passes connections on to `tiny_http` on `127.0.0.1`. The
  certificate is the app's own or the user's. `vendor/tiny_http` is a copy with one fix.
- The login is HTTP Basic; only an Argon2 hash is stored.
- Without `allow_control` everything but `GET` gets a 403. "Take control" in the page only
  guards against accidental taps.
- **Window only**, without a REST route: installing programs and updates, the log, and
  opening pages in the browser. Of those only the project's own and addresses the app
  turned away as copy-protected.

## Programs and updates

- `tools.rs` fetches yt-dlp and mpv (on Linux an AppImage) into the data folder and checks their
  checksums. For each program the settings hold where it comes from: fetched, the user's own
  file, or next to the app or on the `PATH`. Until one is chosen, a fetched one wins. Nothing
  is installed without a press of a button.
- `ytdl.rs` holds the arguments for every start of yt-dlp, the app's and mpv's, among them the
  JavaScript runtimes. A yt-dlp too old to know those options does not get them.
- `updates.rs` asks GitHub for the newest release; tauri-plugin-updater installs it after
  checking its signature.

> [!CAUTION]
> The signing key is the GitHub secret `TAURI_SIGNING_PRIVATE_KEY`. If it is lost,
> installed apps can never update themselves again, because they accept no other key.

## Texts and languages

Every text of the interface is in `src/i18n.ts`, German and English side by side; the HTML
names its key in `data-i18n…`. Messages of the backend are in `error.rs`. The language is
part of the state, so the window and all browsers show the same one.

## Modules

<details>
<summary>Backend, <code>src-tauri/src/</code></summary>

| File | Content |
| --- | --- |
| `player.rs` | The outputs: loading, playback, offset, queue, further picture windows. |
| `sync.rs` | When to change the speed, when to seek. Pure functions. |
| `mpv/` | mpv's messages (`protocol.rs`), a running mpv (`process.rs`), controls in further windows (`picture.lua`). |
| `source.rs`, `pool.rs` | What an output plays, and what there is to play. |
| `downloads.rs`, `ytdl.rs` | Videos of sites; what the user sets for yt-dlp, and copy protection. |
| `growing.rs` | Reading files that are still being written. |
| `listen.rs`, `links.rs` | Sound for browsers, and which of them are linked. |
| `waveform.rs` | Waveforms for the clips, kept in the cache. |
| `picture.rs`, `picture_window.rs`, `picture_windows.rs` | The picture inside the app and detached. |
| `commands.rs`, `http.rs` | The two ways in: Tauri commands and REST. |
| `tls.rs`, `login.rs`, `files.rs` | HTTPS, login and folder listings for the remote control. |
| `tools.rs`, `updates.rs` | mpv and yt-dlp; new versions of the app. |
| `settings.rs`, `setup.rs`, `last.rs` | Settings, project files, and what was set up last. |
| `error.rs`, `lang.rs`, `log.rs` | Messages in both languages, the language, the log without credentials. |

</details>

## Tests

| Command | What |
| --- | --- |
| `pnpm test` | Helper functions of the interface, texts of the pages |
| `cargo test` | Unit tests, without mpv or a device |
| `cargo test -- --include-ignored` | Also a real mpv without picture and sound (`tests/playback.rs`); needs mpv and ffmpeg |

## Releasing

```mermaid
flowchart LR
    raise["Raise the version,<br>write CHANGELOG.md"] --> push[Push main]
    push --> ci[CI] -- passed --> draft[Draft release]
    draft --> build["Installers for Linux and<br>Windows, x64 and ARM64"] --> publish["Publish,<br>set the tag"]
```

The version stands in `package.json`, `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json`.
With a suffix such as `-beta.1` it becomes a pre-release. The release's text is the
version's section in the changelog. Starting "Build" by hand makes installers to try.

> [!NOTE]
> The app was called Audio Sync Route up to 1.0.0; the binary keeps that name. The
> identifier is `de.keksgauner.syncroute` since 2.0.0, and `adopt_old_folders` in `lib.rs`
> moves the old folders over.

## Known limits

- With streams a seek is less precise, with mpv 0.34 by up to a quarter of a second. The
  output makes up for that within two seconds.
- Devices report their delay with differing accuracy, Bluetooth especially. The offset per
  output is there for that.
- On Windows ARM64 and a second screen are not tried out.
