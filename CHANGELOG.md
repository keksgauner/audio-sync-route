# Changelog

Changes per version, from the user's point of view. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [2.1.0] - 2026-12-26

### Changed

- A lost connection is told once, in a popup below the app's name instead of in its place.
  In the picture it only shows in full screen and in the picture's own window.
- A new installation is not reachable on the local network until that is switched on in the
  settings. Whoever has it on keeps it.
- The texts on copy-protected pages (DRM) say what happens: they open separately in the browser.
- The bar at the bottom only shows while the picture's own controls are not to be seen. Those
  have a stop button now, and the resolution is chosen above the picture.
- At an entry of the pool the "i" stands alone on the left, and the bin in the middle beside the
  scissors and "dB".
- The queue no longer explains itself while it is empty.

## [2.0.5] - 2026-12-26

### Added

- "dB" at an entry of the pool opens a window that makes it louder or quieter, by up to 24 dB.
  The waveform shows how loud it will be, with what would distort in red, and it is heard at
  once. "Up to full level" finds the most without distortion. It is saved with the project.

### Changed

- A click on the speed below a picture opens a list instead of going on to the next speed.

## [2.0.4] - 2026-12-26

### Added

- Entries of the pool can be dragged into the queue, to any place in it.
- The "i" at an entry of the pool tells more: resolution, frame rate, video format, size, bit
  rate, and sample rate and bit rate of each audio track.

### Changed

- The buttons of an entry in the pool are always in view, in a bar below it: the bin and "i"
  at the left, the scissors in the middle, "+" at the right. "More" is gone.
- The "i" opens a window instead of pushing the list down.
- At an entry that failed the bin takes the place of "+", and cutting is not offered. An
  uploaded file that failed has only the bin and the "i".

### Fixed

- The log no longer fills with calls to update FFmpeg and to send in samples. FFmpeg is part
  of mpv, and what those lines are about does not disturb playback.
- A stream with an end was at times taken for a live one: linked browsers stayed silent, and
  its place was not kept.

## [2.0.3] - 2026-12-26

### Added

- A line at each entry of the pool shows how far the video is downloaded, with the percent
  while it is under way. It is green once all of it is there.

### Changed

- The search in the pool stands beside its title.
- An entry of the pool shows its name, "Stream" and at the far right its length. "+" stands
  below; "Cut" and "Delete" are under "More", with an "i" that tells about the entry.

## [2.0.2] - 2026-12-26

### Added

- On Linux the app can fetch mpv as well: "Fetched by the app" is there as a source.
- "Sync" shows for each output how far it is from the main one. Green dots are in sync, blue
  ones too early, red ones too late; a delay you set moves them to plus. Choose between a
  pendulum with its course, a pendulum with a trail, the course over time and one line for
  each output.
- A search in the pool: type part of a name, an address or a language, and only the entries
  that match are shown.
- A setting limits how large a file may be that a browser sends (10 GB unless changed).
- A setting limits how fast videos are fetched and browsers in the network are served.

### Changed

- The picture's own window and the further ones have the same controls in the same order as
  the picture in the app.
- The bar at the bottom looks like them and steers everything: the place in the film, play,
  10 seconds back or ahead, stop. Speed and volume are at the picture, and in the bar only
  while no picture is shown.
- While a playlist is read, the pool says so beside its title; the film's title stays.
- The deviation shown at an output is positive when it plays later than it should, as in
  the graph.
- In a browser "Files" opens the files of that device and uploads them; with nothing loaded
  yet they are put on the outputs at once. "Open film" is only at the computer. What the
  ways to add something do is told once, behind an "i".
- In a browser "Link this device" is always in view; its delay is under "More".
- A browser that lost the connection says so at the top left wherever the page is scrolled
  to, and in the picture; the latter can be switched off in the settings.
- The boxes of the pool and the queue are of one size, and the fields in the settings stand
  in one column. An error in the pool takes one line; a click shows all of it.

### Fixed

- Hiding the picture with the eye and showing it again left remains of the page in its place.
  The eye also stays where it is now when the picture is hidden.
- Videos of sites did not open while the picture was switched off.
- A change of the picture's quality could jump to the start of the film for a moment.

## [2.0.1] - 2026-12-26

### Added

- What failed to load or broke off while streaming or downloading says so in the pool and
  can be loaded again there. Outputs that play it go on where they were.
- Files whose upload from a browser failed can be uploaded again without choosing them anew.
- A button in the queue goes on to the next title at once. The controls of the picture have
  it as well, also as the key N.
- The picture in the app's window has controls below it, with full screen on the same
  screen. In a browser they show over the picture, not only in full screen.
- The settings let you choose where mpv and yt-dlp come from: fetched by the app, a file of
  your own, or the one on your computer. Your own file now stays where it is.
- Settings for YouTube: which JavaScript program yt-dlp uses, and whether it may fetch its
  own scripts for it.

### Changed

- The queue is a box of its own to the right of the pool and always there. At its top it
  shows what plays right now.
- The scissors open a window with the waveform of the title. The part to keep is set with a
  handle at each end, or typed as a time.
- The controls of the picture are tidier: the place in the film has a line of its own, the
  buttons are symbols, and one switches the sound off (also the key M).
- "Add" offers the film first, then files, then addresses.
- The remote control is on from the start, encrypted (HTTPS), and browsers may control,
  upload, link and show the picture. It asks for no login until you set one. Settings saved
  earlier stay as they are.
- Fetched videos stay longer, so that opening one again does not fetch it again: the ten
  used last, for a week; those in the pool do not count. The settings change the number.
- Messages pop up above the playback bar and can be closed. They no longer push the page
  down, nor repeat what an entry of the pool says already.
- "Allow uploads from the browser" is back under "Remote control in the network".

### Fixed

- YouTube: besides Deno also Node.js, QuickJS and Bun are used if they are installed. If
  none works, the message says what is missing instead of "Requested format is not available".

## [2.0.0] - 2026-12-26

### Added

- A queue beside the pool: "+" at an entry lets it play once what comes before has
  ended, on the main output and on every output that played the same title.
- The address of a playlist asks how many of its videos to take and puts them in the
  pool and the queue. Before, only its first video played.
- An entry of the pool can be cut: the scissors set where it begins and ends.
- Settings for the programs: yt-dlp can take the cookies of a browser, and both yt-dlp
  and mpv take further arguments.
- A site that refuses a video (HTTP 403) now says what often helps: updating yt-dlp,
  a browser's cookies, or installing Deno.
- The settings limit the sound quality of videos from the web, as they do the resolution.
- Where there is no picture to show, as with music, radio and live streams in a browser, a
  small animation plays with the title and what it is.
- Copy-protected pages (DRM), such as Netflix, are named as such. A new setting
  under "Experimental" offers to open them in the browser, where they can play.
- Every further picture window of the app has controls as well.
- The picture's window in a browser has controls, for whoever may control playback, and
  a browser can open up to four of them.
- In a browser the picture fills the screen with its controls at the press of a button; a
  phone turns it sideways where its browser allows that.

### Changed

- In the settings "General" holds language and look, and "Picture and sound" the quality of
  videos from the web, uploads and the waveform.
- What is live says "Live" in the pool as well, and in place of the time at the bottom.
- The bin that takes a file off an output stands to the right of the file.
- What went wrong with mpv or yt-dlp stands right below that program.
- In the browser "Take control" stands below the picture.
- How far a video is fetched is shown in the pool, not above the picture.
- Whether a version is the newest stands right behind it, for the app and for mpv and
  yt-dlp; the line below only holds the buttons.
- The package is named `de.keksgauner.syncroute`. Settings, fetched programs and the last
  state move over from the old folders at the first start.
- Projects are saved with the ending `.srproj`. Files ending in `.asproj` still open.
- The log can be searched; "Only warnings and errors" is gone (search for "warning"
  or "error"), and the export stands at the top right.
- In the browser "Upload from this device" is a way in the "Add" menu.
- An entry can always be removed from the pool; the outputs that play it lose it too.

### Fixed

- Updating mpv or yt-dlp on Windows waits for a virus scanner that still holds the new
  file, and keeps the old program if the new one cannot take its place.
- A radio station is played as the live stream it is. Before, the app took it for a file
  and fetched it without end, so that it took up more and more of the disk. Of every
  live stream only the last stretch is kept, in memory.
- Further picture windows stay open when another film is loaded or another output becomes
  the main one, and show what plays then.
- An output that cannot be loaded again no longer keeps the others from playing.

## [1.5.0] - 2026-12-26

### Added

- Programs: "Look now" asks whether a newer mpv or yt-dlp is out, and "Update" only
  appears once one was found. Before, it was offered without knowing.
- The mpv the app fetched on Windows can be removed again, like yt-dlp.
- "Own file …" takes a program file of your own as yt-dlp, on Windows also as mpv.
- A version with a suffix such as `-SNAPSHOT` is released as a preview.

### Changed

- mpv is marked as required, yt-dlp as optional.
- "Open" moved into the pool as "Add": files and addresses go into the pool and play
  right away while nothing is loaded. "Add files" and "Add addresses" are gone.
- Outputs are slimmer: the pool's list sits above track and device, "Remote only" is a
  button in the bar at the left, and "More" only holds the delayed start. "Choose file"
  and "Stream address" at the output are gone.
- The info texts in the settings are shorter.
- The eye above the picture switches it off and on in the window as well; the setting
  "Always show the film's picture" is gone.
- In the browser "Link this device" sits above the picture and starts open, with "Take
  control" beside it. Its colour tells who controls playback.
- "Look now" stands first in its row and no longer moves.

### Fixed

- The picture no longer vanishes while a menu is open that does not cover it.

## [1.4.1] - 2026-12-26

### Changed

- Each output device belongs to one output: a device another output plays on is greyed
  out in the list. Two tracks on one device were only heard mixed.
- With the picture in a window of its own, the app always shows the tiles for the
  windows, with the one for a further window, also before a film is loaded. The long
  hint about full screen and the controls is gone.

## [1.4.0] - 2026-12-26

### Added

- Previews: switched on in the settings under "Update", the app also offers beta versions.
  As before, nothing is installed until "Install and restart" is pressed.
- The notes of a release list the checksums of its files and link to all changes.

### Changed

- The settings have a section "Update" of their own: the version installed first, below
  it what is new and the buttons for it. "Programs" is laid out the same way.

### Fixed

- After a restart the position was often no longer kept while playing, and a chosen
  speed was forgotten when a live stream was playing. The position is also kept when the
  playback window was closed before the app.
- On a phone the "Open" menu reached past the left edge of the screen; small buttons are
  easier to hit with a finger now.
- In the dark look the text on the "Open" button was hard to read.
- A failed look for a new version or a failed installation is told in the settings, too.
- Sources added to a pool that was almost full stayed on "loading" for good.
- The picture window's speed button is named in English when the app is.

## [1.3.4] - 2026-12-26

### Added

- A red bin beside an output's name takes off what it plays, now on the main output too.
  It stays in the pool and can be chosen again under "More".

### Fixed

- The page in the browser sometimes stayed empty or without a reaction: of several
  connections opened at once, some were never answered.

## [1.3.3] - 2026-12-25

### Added

- In the browser the picture can be moved into a window of its own, for example onto a
  projector, and brought back.
- Each browser can hide the picture for itself. It is then not loaded there either.
- The app keeps what was set up last and brings it back at the next start: outputs,
  sources, pool, volume, speed and position. Saving to a file is only needed for more
  than one setup.

### Changed

- The app starts with one output instead of two; add more with the plus. A browser that is
  linked starts with the main output, not with the second one.
- On Windows the picture is shown in the app too, instead of opening a window at once.
  The button above it moves it into a window of its own with controls; closing that
  brings it back.

## [1.3.2] - 2026-12-25

### Added

- Playback speed, from half to three times, next to the volume and in the picture's own
  window. All outputs, picture windows and linked browsers keep in step, and voices keep
  their pitch.
- Resolution for videos of sites such as YouTube, up to the best there is (4K and more).
  Change it in the player while the video plays: it goes on until the other picture is
  there. "Videos from the web" in the settings holds the choice; it starts at 1080p.

## [1.3.1] - 2026-12-25

### Added

- A pool above the outputs: every file and address is there once, with all its audio
  tracks. Drag a track, or the whole entry, onto an output or onto the bar below for a new
  output, or choose it under "More". Whatever is opened some other way appears there too.
- Files can be dragged from the file manager into the window; they go into the pool.
- "Allow uploads from the browser" in the settings: a phone or another computer can then
  send audio and video files into the pool. Off at the start.
- A log in the settings: what the app, mpv and yt-dlp report, with a filter for warnings
  and errors. "Export log" writes it to a text file, earlier sessions included.
- "Allow control from the browser" in the settings. Switched off, only the computer
  controls playback; browsers can still watch and listen.
- While a video of a site is fetched, the app shows how far it is, and opening can be
  cancelled.
- Further picture windows and waveforms also work with videos of sites.

### Changed

- A video of a site such as YouTube is fetched only once, by the app, for all outputs,
  picture windows and browsers. If it has several languages, each is fetched once. It
  plays while the rest is still arriving, and the last few videos are kept for next time.
  The picture has at most 1080 lines.
- Browsers can listen to files, videos and streams after a moment instead of only once
  the whole sound is ready.
- A browser on the remote control only watches and listens at first. "Take control"
  lets it control playback.
- The tiles for picture windows are in the picture's own place while it is detached.
- Videos of sites are shown with their title.
- Saved outputs include the pool.
- "Link this device" shows a symbol for linked, connecting, not linked or no sound.

### Fixed

- Switching HTTPS on or off left open pages without an answer. They now move to the new
  address by themselves, and switching no longer waits for running requests.
- A linked browser that lost the connection or its sound stayed silent. It now links
  again by itself.
- A short hiccup of an output, for example with a stream, no longer unloads everything.
- If a video cannot be fetched, the reason the site gives is shown.

## [1.3.0] - 2026-12-25

### Added

- The app can install new versions itself: "Install and restart" in the notice and under
  "About". It checks the project's signature first and installs nothing without being
  asked. On Linux packages ask for your password. This works for updates after this
  version; get this one from the download page once more.

## [1.2.1] - 2026-12-25

### Added

- Streams and pages of video sites also reach the browser on the remote control: a
  linked browser plays their sound, and their picture is shown there. The app fetches
  both first, which takes a moment with long videos; the picture needs yt-dlp. Live
  streams are not possible.
- "Link this device" has its own mute button and a test tone.
- "Appearance" in the settings: light, dark, or the same as the system, which is the
  default. Every browser on the remote control has its own choice.

### Changed

- "Link this device" is tidier: volume and delay have a line of their own, and the
  delay can be changed in steps of 10 ms and reset.

### Fixed

- The address of a playlist, for example on YouTube, failed to open. Its first video is
  played now. The address of a video inside a playlist plays that video.
- The list of outputs under "Link this device" no longer becomes huge when a device has
  a long name.

## [1.2.0] - 2026-12-25

### Added

- A section "Programs" in the settings: it shows whether mpv and yt-dlp are there and
  in which version. "Download" fetches the newest yt-dlp, "Update" renews it later; on
  Windows the same goes for mpv.
- A notice at the top of the window while mpv is missing.
- HTTPS for the remote control with your own certificate: choose "From my own files" and
  name the certificate and the key (PEM), for example from Let's Encrypt. The
  certificate made by the app stays the default.
- A notice when a newer version is out, with a button to the download page. The app
  asks GitHub at its start, which can be switched off under "About" in the settings,
  and installs nothing by itself. "About" also shows the version and leads to the project.

### Changed

- The Windows installers no longer contain mpv and yt-dlp. After installing, press
  "Download" in the settings under "Programs"; the app then always gets the current ones.

## [1.1.0] - 2026-12-25

The app is now called Video Audio Sync Route. Your settings stay. On Windows the new
version installs next to Audio Sync Route 1.0.0: remove the old one in "Apps".

### Added

- English as a second language of the interface. Choose it at the top of the settings.
- The picture in a window of its own, for a projector or a second screen, with its own
  controls and keys (Linux). While it is detached, a plus tile opens further picture
  windows for more projectors; each can be closed in the app.
- Linking: a browser on the remote control can link to an output and play its sound
  itself, for example a phone with headphones. It keeps in step with the film and has
  its own volume and delay. Muting the output or changing its volume in the app applies
  to the linked browsers too. Each output shows how many browsers are linked.
- The film's picture in the browser on the remote control, kept in step, if allowed in
  the settings.
- "Remote only" per output: no sound on the computer, only in linked browsers.
- "No sound on the computer" as a device. New outputs start with it, so nothing plays
  on a device you did not choose. Output 1 still starts on the system default.
- Optional login (user name and password) and optional HTTPS for the remote control.
- Buttons to jump 10 seconds back and ahead, and one volume for all outputs together.
- "Reset" puts everything back as at the start.
- Installers for ARM64, for Linux and Windows.
- The Windows installers now include mpv and yt-dlp. Nothing has to be downloaded
  separately, and addresses of video sites such as YouTube can be opened as a stream.

### Changed

- New outputs start at 60 % volume, so that one can be made louder than the others.
- Saving, loading and resetting the outputs share one menu next to "Open".
- The "Open" menu says that it replaces what is loaded.
- Volume, mute and test melody of an output share one line. The start offset moved
  under "More".
- A single file opened with "Separate files" fills one free output and leaves the
  others as they are.
- The browser shows a lost connection at the top, with how long it has lasted, and the
  page no longer jumps.
- In the browser, "Link this device" folds out, the settings only show "About", and why
  no output device can be chosen is told behind an "i".
- What a setting does is shown when you press the "i" next to it.

## [1.0.0] - 2026-12-25

First version under the name Audio Sync Route (now Video Audio Sync Route), with waveforms in the clips.
