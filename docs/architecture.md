# Architecture

## Purpose

Several audio tracks play at the same time, each on its own output device of the computer.
A typical case: a film with two languages, one over the speakers, one over headphones.
One output is always there, up to eight are possible.

## Building blocks

```
Interface (src/, TypeScript)           same interface in the browser
        │ Tauri commands                        │ REST (http.rs)
        └───────────────┬───────────────────────┘
                     player.rs
        ┌───────────────┼────────────────┐
  mpv (main track)  mpv (output 2)    mpv (output 3 …)
  picture + track   audio track only  audio track only
  → device 1        → device 2        → device 3
```

- **mpv does the playing.** One mpv can serve only one output device, so each output
  runs its own mpv process. The app controls each of them through mpv's JSON interface
  (Unix socket on Linux, named pipe on Windows). mpv ships with ffmpeg and uses it to
  read all common film and audio formats, including AC3 and DTS.
- **The main track sets the pace.** It also shows the picture. Pausing and seeking on
  it take all other outputs along. At the start this is output 1; the tick in the
  bar on the left makes another output the main track. When that happens, the offset of all outputs is
  recalculated relative to the new main track, and the old and the new one restart their mpv, because only
  the main track has a picture.
- **All other outputs follow.** Every 100 ms `player.rs` compares the audio clock
  (`audio-pts`) of each output with that of the main track. `sync.rs` decides: deviations of up to a
  quarter of a second are corrected by a changed playback speed, larger ones by a seek.
  The speed deviates more the larger the error is: below 25 ms by less than
  5 % and therefore inaudibly, from a tenth of a second by up to 20 %, so that outputs are not
  heard apart for long. The pitch stays the same. The offset of an output only shifts its target.
- **The speed the user chooses applies to all.** The corrections come on top of it, and
  distances count in real time, not in seconds of the film (`correction` in `sync.rs`).
  `/api/clock` tells browsers the speed. While the main track is live it is always 1
  (`Inner::pace`).
- **The interface holds no state.** It queries the state four times a second and
  sends commands. In the app window this goes through Tauri commands (`commands.rs`), in
  the browser through the REST API (`http.rs`, see `rest-api.md`). Both ways
  call the same functions of `Player`.

## Backend modules (`src-tauri/src/`)

| File | Content |
| --- | --- |
| `mpv/protocol.rs` | mpv's message format, reading audio tracks and devices. Pure functions. |
| `mpv/process.rs` | Starting an mpv process, connecting to it, sending commands. |
| `sync.rs` | Control loop: when to change speed, when to seek. Pure functions. |
| `player.rs` | The outputs, loading, playback, offset, device test. |
| `source.rs` | What an output plays: a file or a stream. Checks the address. |
| `picture_windows.rs` | The picture in the app window and in its own window on Windows. |
| `picture_window.rs` | The separate window for the detached picture with its controls (Linux). |
| `picture.rs` | The picture window inside the app window that mpv draws into. |
| `commands.rs` | Tauri commands, a thin layer. |
| `http.rs` | REST API and serving the interface to the network. |
| `login.rs` | The optional login for the remote control. |
| `tls.rs` | HTTPS for the remote control: certificate (the app's own or the user's files) and encryption. |
| `tools.rs` | Whether mpv and yt-dlp are there; fetches yt-dlp, and on Windows mpv, into the data folder. |
| `updates.rs` | Asks GitHub whether a newer version is released, and installs it on request. |
| `files.rs` | Folder listings for the remote control. |
| `settings.rs` | Persistent settings. |
| `waveform.rs` | Waveforms for the clips: computing them, keeping them in memory, storing them in the cache. |
| `setup.rs` | Project file: the layout of the outputs, saved to a file and loaded from it (the menu at the top right). |
| `last.rs` | Keeps what was set up last (`last.srproj`) and brings it back at the start. |
| `error.rs` | Error type with the messages for the user, German and English. |
| `lang.rs` | The language of the interface: `de` or `en`. |
| `links.rs` | Which browsers are currently linked to which output. |
| `downloads.rs` | Videos of sites: asks yt-dlp once, fetches each part once into the cache, hands it to mpv while it grows. |
| `pool.rs` | What there is to play, each source once with its tracks; files sent by browsers. |
| `growing.rs` | Reading files that are still being written. |
| `log.rs` | The log: in memory for the settings, in a file for the export. |
| `listen.rs` | Sound for browsers that listen in: writing the audio track as a WAV file and keeping it ready; also fetches the picture of streams. |

## Language

The interface is available in German and English; it is switched in the settings
of the app (`language` in `settings.json`, `de` at the start). The app has one language for everyone: the
window and every browser on the remote control show the same one. It is in the state
under `language`, and the interface follows it.

- All texts of the interface are in `src/i18n.ts`, with both versions of each text
  side by side. Fixed texts in the HTML name their key in `data-i18n` (content),
  `data-i18n-title` (tooltip) and `data-i18n-label` (`aria-label`); when the language is switched,
  they are set again. Texts that depend on the state are fetched by `main.ts` with `t()`.
- Messages from the backend (errors, notices) exist in `error.rs` and `player.rs` in
  both languages. The REST API answers in the language of the app. A
  Tauri command that fails returns both versions (`{"de": …, "en": …}`), and
  the window shows the one in its language.
- The names of the audio track languages ("Deutsch", "German") and the decimal separator
  also follow the language.

## Linking: listening in the browser

A phone or laptop that has the remote control open can play the sound of an output
itself, for example over headphones. This is off at the start and is allowed on the computer in the
settings (`allow_listening` in `settings.json`); the remote control cannot allow it
for itself.

- `listen.rs` has mpv write the audio track once into a WAV file (stereo, 48 kHz),
  in the background as with the waveform. `http.rs` serves it in parts (`Range`),
  each response in its own thread, so that a slow download does not hold up the
  remote control.
- A browser does not wait for the whole file. mpv writes raw samples, and the app puts
  the WAV header in front itself, because it knows the length from the film. The file is
  handed out from its first second on; a reader that comes to the end of what is written
  waits (`growing.rs`).
- If the sound breaks off or the clock is not answered, the browser asks again by itself.
  The sign at "Link this device" shows how it stands (`data-link` on the panel).
- The browser plays the file with an `audio` element and keeps itself in time:
  it asks `/api/clock` twice a second, estimates the clock of the app from that (the
  fastest responses count) and compares it with its own position. It corrects small
  deviations through the playback speed (at most 3 %), large ones
  by a seek. Only at another speed than 1 the browser keeps the pitch: at normal speed
  plain resampling is not heard, stretching would be. This is the same idea as with the outputs on the computer
  (`sync.rs`), only in the browser (`src/listen.ts`, `src/listening.ts`).
- The browser cannot measure how late the sound really arrives at the device. For that
  there is an adjustable delay per device, which the browser remembers.
- So that the sound does not play on the computer at the same time, there is the device "No sound on the
  computer" (`none`) there. mpv then plays with its null driver: the audio clock keeps running, and
  the output stays in time. New outputs start this way, only output 1 starts with the
  system default, so that an opened film can be heard.
- The device is linked to the output: mute, volume, offset and audio track of the
  output apply there as well. The device's own volume is added on top.
- "Remote only" in the bar at the left switches off the sound of an output on the computer and keeps its
  device for later (`remote_only`). The switch is there as long as the remote control is on.
- A linked browser names its output with every request for the clock. `links.rs`
  counts from that how many are linked; one that does not ask for four seconds no longer counts.
- Own volume, delay and output device apply only to the device that listens in; the browser
  remembers them. Browsers allow choosing the output device only on secure pages (`https` or
  `localhost`), so through the network address of the remote control only with HTTPS. Otherwise it is
  switched on the device itself.
- A stream that has an end is written the same way, from the address mpv ended up at.
  It is given up when no browser has asked for it for a minute and a half, because a
  stream that turns out to be live would never end. Limits: no live streams. Some phones stop the sound when the
  screen is locked.

## HTTPS and login for the remote control

Both are off at the start and are set only in the window of the app.

- **Front:** `tls.rs` always holds the port, with HTTPS or without, and passes the
  connections on to the HTTP server (`tiny_http`), which listens only on `127.0.0.1`.
  Dropping the front ends every connection at once; otherwise browsers would keep asking
  over one that nobody answers any more. Whoever comes with `http` where it is `https`
  now, or the other way round, gets a redirect (307), and an open page follows it.
- **HTTPS:** The app does not use
  `tiny_http`'s own way to HTTPS, because it depends on an outdated version of `rustls`.
- `tiny_http` is a copy in `src-tauri/vendor/tiny_http` with one fix; its README says which
  and when the copy can go.
- The app issues the certificate itself and keeps it, so that browsers do not warn anew
  every time. There is a new one before it expires (after a good two years) or when the
  computer gets an address that is not in it.
- Instead, the user can name PEM files of their own (`tls::Source::Files`): the
  certificate, which may hold the whole chain, and the key, in its own file or in the
  same one. They are read at every start of the server and checked before the choice is
  taken over; files that cannot be used are refused and the choice stays as it was.
  Keys with a password are not supported.
- **Login:** HTTP Basic with a name and a password. Only a
  hash (Argon2) is stored. Because the hash is deliberately expensive, `login.rs` remembers the last
  accepted login in memory.

## Pool

`pool.rs` lists every source once, whichever outputs use it; two entries are the same if
their path or address is.

- What is added is opened once by an mpv without picture and sound (`look_into`), so its
  tracks are known before an output plays it. Videos of sites go through `downloads.rs`
  and stay in the cache as long as they are in the pool.
- `Inner::load` tells the pool of everything an output opens, so all ways of opening
  end up there.
- `Player::assign` puts an entry on an output. If the output plays that source already,
  only the track changes and nothing is loaded again.
- An entry an output plays cannot be removed. Nothing but files sent by a browser is
  ever deleted from the disk.
- A browser sends a file as the plain body of `POST /api/pool/upload`; `http.rs` writes it
  to `uploads/` on a thread of its own. It needs `allow_control` and `allow_upload`. The
  name is made safe, and only the endings of media files are taken. These files are back
  in the pool after a restart, and a reset keeps them.
- The page drags with pointer events (`src/pool.ts`), not with the browser's own drag and
  drop: that does not work with a finger, nor in the window on Windows.

## Who controls playback

The window always controls it. `allow_control` in `settings.json` decides whether anyone
else may: without it `http.rs` answers everything but `GET` with 403. If it is allowed,
the page still only watches until "Take control" is pressed. That second step is kept by
the page itself (`sessionStorage`); it guards against accidental taps and is no protection.

## Log

`log.rs` keeps the last 1000 entries for the settings and writes all of them to
`logs/app.log`, which is put aside at 2 MB. It gets mpv's warnings
(`request_log_messages`), what yt-dlp prints, errors of commands and of the window, and
when the picture window is shown, hidden or detached. Credentials and queries are cut
from addresses before anything is written, and the home folder becomes `~`. Only the
window can read and export it.

## Programs the app relies on

`tools.rs` starts `mpv --version` and `yt-dlp --version` to tell what is there; the
window shows a notice while mpv is missing. What the app fetches lies in `tools` in
its data folder and wins over a program next to the app or on the `PATH`:

- **yt-dlp:** the file for the system from the newest release of yt-dlp/yt-dlp, checked
  against the release's `SHA2-256SUMS`. mpv gets its place as `ytdl_hook-ytdl_path`.
- **mpv, Windows only:** the plain build for x64 or ARM64 from the newest release of
  shinchiro/mpv-winbuild-cmake, checked against the SHA-256 GitHub lists for the file,
  then `mpv.exe` is taken out of the 7z archive. On Linux there is no such build to
  fetch; mpv comes from the package manager.

The checksums come from the same place as the files, so they catch a broken download,
not a release that was tampered with. A new program applies to what is loaded from then
on. Fetching is offered in the app's window only: `tools`, `check_tools`, `fetch_ytdlp`,
`fetch_mpv`, `remove_ytdlp` and `remove_mpv` are commands without REST routes, because
installing programs on the computer is nothing for a remote control.

The queue is a list of pool ids in `player.rs`. The sync thread sees the main output at
its end (`eof-reached`) after it has played, takes the next id that the pool can play,
and loads it on the main output and on those with the same source (`play_next`). A video
of a site is fetched first, with the lock released. `Downloads::playlist` asks yt-dlp
for the entries of a playlist without fetching anything (`--flat-playlist`).

`check_tools` asks whether newer programs are out, and only after that does the window
offer "Update". It asks for the page of a project's latest release and reads the tag from
where it leads, which does not count against the limit of GitHub's API. yt-dlp and the
mpv of a Linux system are compared by version. The builds of mpv for Windows are named
after their day, and mpv itself does not tell which one it is, so the app notes the
build it fetched in `mpv.release` next to it.

`updates.rs` asks GitHub's API for the newest published release and compares the
version numbers. If previews are switched on (`preview_updates`, off at the start), it
asks for the list of releases instead and takes the highest version in it. `open_project` opens the release's page in the browser, and nothing but
pages of the project.

On "Install and restart" `install_update` lets tauri-plugin-updater do the rest: it reads
`latest.json` of that release, fetches the file for the kind of installation the app
came from, checks its signature and installs it. A package (`deb`, `rpm`) asks for the
password through the system, an AppImage replaces its own file, on Windows the installer
takes over. An app that came from none of these, such as one built by hand, only offers the
download page (`installable`). All of this is window only as well.

The signature is the project's own (minisign), not one of Windows or a distribution. The
public key is in `tauri.conf.json`, the private one is the GitHub secret
`TAURI_SIGNING_PRIVATE_KEY`. The signature also covers the version
(`requireSignedVersion`), so an old installer cannot pass for a new one. **If the private
key is lost, installed apps can never be updated again by themselves**, because they accept
no other. Only the builds on GitHub sign (`tauri.release.conf.json`); building the app
yourself needs no key.

A version on `main` without a tag is released by `build.yml` as soon as CI has passed: it
makes a draft, builds the installers, writes `latest.json` with `.github/latest-json.mjs`
once all of them are there, adds `SHA256SUMS.txt`, a table of the checksums and a link to
all changes since the last version, and then publishes the draft, which sets the tag. Until then
no app sees anything of it. A version with a suffix (`1.4.0-beta.1`) becomes a
pre-release at GitHub, which "latest" passes over. Its `.msi` carries the number without
the suffix, because Windows Installer knows numbers only.

## Waveform in the clips

If the waveform is switched on in the settings (`show_waveform` in
`settings.json`, off at the start), each clip shows the waveform of its file and audio track.
For this, `waveform.rs` has a separate mpv write the audio track as fast as possible into a
small raw file (`--ao=pcm`, mono, 8 kHz, 8 bit) and remembers the loudest value for every
25 ms. A film of an hour and a half takes about twenty seconds; that is why
this runs in the background, one file after the other, and the result is then in the
cache folder of the app. The interface asks until the waveform is there, and draws only
the visible part of the clip. Streams have no waveform.

## Picture in the window

mpv can draw into a foreign window (`--wid`). For this, `picture.rs` creates a small window of its own in
the app window and passes its number to the main track.
The picture is therefore not part of the web page, but lies on top of it:

- Above the outputs is the preview: at the top the name of what the main track
  plays, below it the field for the picture (`#picture`), even before anything is loaded. If the source has a picture, the interface reports the position of the field on every
  change (`set_picture_rect`), and `picture.rs` moves the picture window exactly over it.
  Without a picture the window stays away and the field shows a notice.
- Whatever has scrolled out of the window or would lie under the playback bar is
  cut off, not scaled down.
- The picture window covers everything beneath it. As long as the Open menu or a dialog
  is open, and in the settings, the interface therefore reports "no room", and
  the picture disappears for that time.
- The mouse wheel over the picture would otherwise not reach the page. The picture window therefore takes
  it itself and has the page scroll by the same distance; mpv
  gets no mouse input (`--input-cursor=no`).
- The button on the left above the picture detaches it, for example for a projector: for this, `picture.rs` moves the
  picture window into a window of its own, and mpv keeps drawing without interruption.
  If there is a second screen, it appears there in full screen. Double-click, F or F11
  toggle full screen, Esc leaves it, and closing brings the picture back into the app.
  The controls (`picture_window.rs`) lie as a separate GTK window on top of the picture and
  disappear three seconds after the last mouse movement.
- On Windows (`picture_windows.rs`) a child window lies over the web view in the same way.
  In it is a disabled one for mpv, so that the mouse passes mpv by. Detached, both move
  into a second window of the app, whose page (`controls.html`, `src/picture-controls.ts`)
  holds the controls; the picture covers the page and is cut off above them while they
  show. That window is made anew each time, since the app ends with its last window.
- While the picture is detached, the page shows in its place a tile per picture window and one that
  opens a further window (`Player::add_picture`), for one more projector. Each is an mpv
  of its own without sound in its own window, playing the main track's file. It follows
  the main track like an output does, only by its picture's clock (`time-pos`) instead of
  its sound's. At most four, for files and fetched videos only: another stream would be
  fetched once more and need not arrive at the same moment. A window the user closes simply goes; a new film on the
  main track closes them all.
- In the browser the picture is a silent video element (`src/browser-picture.ts`) that
  plays the main track's file from `/api/picture` and steers itself by `/api/clock`, with
  the same rules as a linked browser's sound (`src/listen.ts`). It is allowed on the
  computer (`allow_picture` in `settings.json`) and works for files the browser can
  decode; nothing is converted.
- The browser's own window for the picture is a page of its own (`picture.html`,
  `src/picture-page.ts`), so it goes on when the page that opened it is closed or loaded
  anew. The two find each other over a `BroadcastChannel` (`src/picture-link.ts`). While
  the window is open, or the picture is hidden on the device, the page loads none itself.
- For a stream that is not a fetched video yt-dlp fetches the picture into the cache first (`Listening::get_picture`),
  because a browser may not or cannot open most streams itself. The page asks
  `/api/picture/status` until it is there.
- The eye above the picture switches it off and on (`show_video` in `settings.json`).
  mpv then plays without a video track, and the field disappears.

On Linux this works only with X11. On a Wayland desktop the app therefore runs through
XWayland (`GDK_BACKEND=x11`, set at startup if an X server is there), and so does mpv for
the main track. If there is no X11, mpv opens its own window as before. The
crates `gtk` and `gdkx11` needed for this exist only for Linux; Tauri brings them along there
anyway.

## Streams

A source is a path or a stream address. `source.rs` allows only
network protocols; mpv's own sources such as `av://` or `edl://` stay blocked,
because the address can come from another computer through the remote control.

Pages of video sites are not opened by mpv but fetched by the app (`downloads.rs`),
because sites soon refuse many requests for the same video:

- yt-dlp is asked once what there is (`--dump-single-json`, with the user's own
  configuration, for example for a login). `Plan::of` picks one picture and the best sound of each language, at most eight. The downloads use that answer
  (`--load-info-json`) and do not ask again.
- The picture has at most `max_height` lines (1080 unless changed), without HDR and in
  H.264 where there is a choice. Each height is a video of its own in the cache.
  `Player::set_max_height` fetches the other one while the old one plays, waits until it
  reaches the current place, and only then loads the main output anew. The other outputs
  have the same sound already and are left alone.
- Picture and sound stay separate files; mpv puts them together (`audio-add`). Outputs
  other than the main one open only the sound.
- mpv reads a file that is still growing from a small server on `127.0.0.1` with random
  names. It can begin as soon as the start is there, if the length is known and the table of
  contents comes first; otherwise the file is waited for.
- This happens outside the player's lock, so playback goes on meanwhile.
- The last four videos are kept in the cache, those in use always. One that nobody uses
  any more is given up after a minute.
- Live streams, direct addresses and what yt-dlp does not know go to mpv as described below.

Each output opens any other stream itself, with its own connection. So that the outputs
still mean the same time, mpv leaves the timestamps of the stream unchanged for
streams (`--rebase-start-time=no`). Each output remembers at which time its
piece of the stream begins (`start`) and where the zero point of its timeline lies (`base`).
If outputs play the same stream as the main track, they share its zero point. This is
necessary for live streams: whoever joins later starts at a later position.

The address can be a playlist. mpv then first reports the end of the list itself with the
reason `redirect` and goes on to the first entry, which `load_file` waits for; the rest of
the list is dropped (`playlist-clear`). The output keeps the address as entered and
remembers the one mpv ended up at (`Slot::address`), so that browsers get the same video.

An output is given up only if its mpv has ended, or has left eight commands in a row
unanswered. A single late answer is noted in the log and playback goes on. While the main
track waits for the network, the others wait with it.

A stream counts as live as soon as its length keeps growing after loading. Playback
then starts at the position from which all outputs have sound.

## Tests

- Unit tests are in the modules and need neither mpv nor an audio device.
- `src-tauri/tests/playback.rs` controls a real mpv without picture and sound
  (`--vo=null --ao=null`) with a test film generated by ffmpeg. These tests are
  marked as `ignored`, because they need mpv and ffmpeg:
  `cargo test -- --include-ignored`. The CI runs them.
- `tests/*.test.mjs` checks the helper functions of the interface: `pnpm test`.

## Building and releasing

Requirements for development: Node.js, pnpm, Rust, mpv, ffmpeg (for tests only) and
the [Tauri system packages](https://tauri.app/start/prerequisites/).

GitHub Actions builds the installers (`.github/workflows/build.yml`):

- **Release:** raise the version in `package.json`, `src-tauri/Cargo.toml` and
  `src-tauri/tauri.conf.json`, write the version's section in `CHANGELOG.md`, then push
  the tag, for example `git tag v1.1.0 && git push --tags`. The job `release` makes a
  draft release whose text is that section plus `.github/release-downloads.md`; without
  the section it fails. The installers are then attached to the draft.
- **Systems:** Linux and Windows, each for x64 and ARM64, on GitHub's own runners.
- **mpv and yt-dlp:** neither is part of an installer. The Linux packages name mpv as
  a dependency and recommend yt-dlp.
- **Name of the packages:** the app was called Audio Sync Route up to 1.0.0. The binary
  keeps that name; the Linux packages declare that they replace `audio-sync-route`. The
  identifier is `de.keksgauner.syncroute` since 1.6.0; `adopt_old_folders` in `lib.rs`
  moves what lay under `de.keksgauner.audiosyncroute` over at the start.
- **Test build:** start the "Build" workflow manually; the installers are available as artifacts
  on the workflow run.

## Known limits

- On Wayland without XWayland the picture appears in a separate mpv window instead of in
  the app window. Closed there, it comes back with the next "Play".
- The picture in the app window has no full-screen mode; the separate picture window is there for that.
- With streams a seek hits the position less precisely than with files, with older
  mpv (0.34) by up to a quarter of a second. The output corrects this through the
  speed; that then takes one to two seconds.
- mpv must be present. The Linux packages (`.deb`, `.rpm`) require it as a
  dependency and recommend yt-dlp; on Windows the app fetches mpv on request; with the
  AppImage mpv has to be installed by the user.
- On Windows mpv, fetching it, and the picture in the app and in its own window were tried
  on x64 with one screen; ARM64 and a second screen were not. Unpacking the Windows build
  of mpv is also covered by a test that runs on Linux.
- Further picture windows are mpv's own and have no controls, only full screen.
- yt-dlp ages quickly: when a video site changes, an older yt-dlp stops working with it.
- Two devices have their own clocks and report their delay with differing accuracy
  (Bluetooth especially inaccurately). The offset per output compensates for that.
