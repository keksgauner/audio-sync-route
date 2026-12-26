# Features

Everything Video Audio Sync Route can do, briefly. How it works inside is described in
[architecture.md](architecture.md).

## Opening

| What | How |
| --- | --- |
| Files | "Add" in the pool → "Files". In a browser these are the files of that device; they are uploaded. |
| A stream | "Add" → "Addresses": `http`, `https`, `rtsp`, `rtmp`, `srt`, `udp`, `rtp`, `mms`. |
| A page of a video site | "Addresses" with the page's address, through yt-dlp. The app fetches the video once for all outputs and plays it meanwhile. A playlist asks how many of its videos to take; they go into the pool and the [queue](#queue). |
| A film with several audio tracks | "Add" → "Open film", only at the computer. It replaces what is loaded, and each output gets a different language. |
| A source for one output alone | Choose it in the list at that output, or drag it there from the [pool](#pool). |

Files and addresses go into the pool. While no output has a source they are put on the outputs at once:
one source on every output, several on one output each. Files can be anything mpv
reads, for example `mkv`, `mp4`, `mov`, `avi`, `webm`, `mp3`, `flac`, `wav`, `ac3`, `dts`.

> [!WARNING]
> Copy-protected content (DRM) cannot be played, and the app does not get around the
> protection. With the setting under "Experimental" it offers to open such a page in the
> browser. It plays there on its own, not in step with the outputs.

## Pool

Files and addresses gather in the pool above the outputs, each once, with its audio tracks.
With more than one entry a search field shows only those whose name, address or tracks
contain every word typed. The line at the lower edge of an entry shows how far a site's video
is downloaded; it turns green once all of it is there.
Below an entry are its buttons: on the left an "i" that opens a window with what is known of it
(address or file, length, size, bit rate, resolution, frame rate, tracks and download), in the
middle the bin, the scissors and "dB" for its volume, and on the right "+" for the queue.

- "Add" brings in files and addresses; files can also be dragged from the file manager
  into the window.
- Drag a track onto an output, or the entry by its handle: the output then gets a track no
  other output plays. Dropped on the bar below the outputs it gets a new output.
- The list at the top of an output offers the same.
- The red bin to the right of that list takes off what it plays; the pool keeps it. Without
  a source on the main output nothing plays.
- The numbers on a track show which outputs play it.
- The bin removes an entry, also from the outputs that play it; it is yellow while one
  does. The file itself stays, unless it was uploaded.
- What did not open, or broke off while streaming or downloading, says why and has a round
  arrow that loads it again beside the bin. An uploaded file then
  only has the bin and the "i". Outputs that play it go on where they were.
- From a browser files of that device are uploaded with "Files" or by dragging them into
  the window, if the settings allow it and up to the size set there. If that fails, "Upload again" sends them once more.
- "dB" makes an entry louder or quieter, by up to 24 dB, on every output that plays it. The
  window shows its waveform as it will be, the old one over it, and in red what distorts with
  the output at 100 %. What is set is heard at once; "Cancel" takes it back. A linked browser
  cannot go beyond its own full volume. Projects keep it.

## Queue

What plays next stands in the queue, a box to the right of the pool. At its top is what the
main output plays right now.

- Drag an entry of the pool, or one of its tracks, to its place in the queue; a line shows
  where it goes. The whole entry is queued either way.
- "+" at an entry of the pool puts it at the end of the queue; an entry may come twice.
  The arrows move it, "×" takes it out.
- The button at the top of the queue goes on to the next title at once.
- When the title of the main output ends, the next one starts on the main output and on
  every output that played the same title. Outputs with something else keep it.
- What has no end, a radio or a live stream, cannot be queued: the next one would never
  have its turn.
- An address of a playlist at a video site asks how many videos to take, at most 200.
  They go into the pool and into the queue, in the list's order.
- The scissors at an entry of the pool open a window with its waveform. Drag the
  handles to where it begins and ends, move them with the arrow keys (finer with Shift), or type "From"
  and "To" as `1:23.5` or in seconds. "+" and "−" zoom. Play starts there, and at the end the
  next title follows.
  The timeline still shows the whole title.
- Queue and cuts are not saved with a project and are gone after a restart.

## Outputs

- Two to eight outputs. The bar at the left edge adds one (plus), moves it (handle),
  makes it the main track (tick) or removes it (minus).
- Each output has a name, an audio track, a device, a volume, mute and a test melody.
  The melody differs per output; the button lights up green if the device plays, red if
  it cannot be opened.
- Devices: every sound device of the computer, the system default, or "No sound on the
  computer". Output 1 starts on the system default, the others without sound.
- Each device belongs to one output: what another output plays on is greyed out in the
  list. "No sound on the computer" can be chosen as often as wanted.
- Volumes start at 60 %, so that one output can be made louder than the others.
- The main track sets the clock and shows the picture. The others follow it and are
  corrected all the time; each shows how far it currently is from its place.
- Start offset per output, under "More" (its only content) or by dragging the clip on the timeline: for a
  device that sounds early or late, as Bluetooth headphones do.
- "Remote only", the screen in the bar at the left of an output: the output is silent at the computer and heard only in
  browsers linked to it.

## Playback

- Play, pause, stop, a position slider, and buttons that jump 10 seconds back or ahead.
- Speed: from half to three times, for everything together, and voices keep their pitch.
  It stays for the next film; "Reset" sets it back. A live stream plays at its own speed.
- One general volume for all outputs together, on top of each output's own.
- All of this is in the controls of the picture. While they are not to be seen, because the
  picture is off, in its own window or scrolled away, a bar at the bottom has it instead.
  The resolution of a video from the web is chosen above the picture.
- A timeline with one clip per output, a zoom bar, and optional waveforms in the clips
  that help to line tracks up.
- "Sync" below the timeline shows for each output how far it is from the main one: plus is
  later, minus earlier. Green is where it should be (within 20 ms, a set delay included),
  blue too early, red too late. The dashed line is the delay that is set. Four ways of
  drawing it can be chosen; each window or browser keeps its choice.
- Radio and live streams are marked "Live" and have no fixed end, so no time is shown.

## Picture

- The film's picture is shown in the app, above the outputs.
- The button at the top left of the preview moves it into a window of its own. With a
  second screen or projector attached it opens there in full screen. Its controls
  (play, jump, position, volume, speed, full screen) appear when the mouse moves. Keys: space,
  left and right, up and down, F or F11, Esc.
- While the picture is in its own window, the app shows a tile per picture window and a
  tile with a plus: it opens another window with the same picture, for one more
  projector. Up to four more are possible, for files and videos of sites, not for live
  streams. Each has the same controls and is closed with the cross on its tile. They stay
  open when another film is loaded.
- Resolution: with a video of a site such as YouTube, a list in the player shows what the
  site offers. The old picture plays on until the new one is there. The choice also
  applies to the next videos and is in the settings as "Videos from the web"; it starts at
  1080p. Files, direct streams and live streams play in their own resolution.
- The eye above the picture switches it off and on.
- Without a picture, as with music and radio, an animation plays in its place, with the
  title and what it is.

## Saving and resetting

The app keeps by itself what was set up last: outputs, devices, volumes, offsets,
sources, pool, speed and position. At the next start it is all there again, paused. What
cannot be loaded, say from a drive that is not connected, is tried again at the start
after that, unless you have changed something in between.

The menu at the top right:

- **Save outputs**: writes outputs, devices, volumes, offsets, sources and the pool to a file
  ending in `.srproj` (older files end in `.asproj` and still open). The film and audio files themselves are not copied.
- **Load outputs**: reads such a file and replaces the current outputs.
- **Reset**: removes everything loaded and puts the outputs back as at the start. The
  settings and uploaded files stay. It asks once before it does so.

## Remote control in the browser

Off until "Reachable on the local network" is ticked in the settings. It is then encrypted
and everything below is allowed, unless switched off there. A phone or another computer on the same network opens the address shown there and gets the same interface as the app.

| Setting | What it does |
| --- | --- |
| Address and port | Where the remote control can be reached: this computer only, one network, or all. |
| Login | The browser asks for a user name and a password. Only a hash of the password is stored. |
| Encrypted (HTTPS) | Encrypts the connection with a certificate of the app's own; every browser warns once. |
| Allow control from the browser | A browser may control playback after pressing "Take control". Switched off, only the computer can. |
| Allow uploads from the browser | A browser that may control playback can send audio and video files into the pool. |
| Largest file to upload | Larger files are turned away; 10 GB unless changed. |
| Allow linking in the browser | A browser may link to an output and play its sound itself. |
| Allow the picture in the browser | A browser may show the film's picture. |
| Show a lost connection in the picture | In a browser only, and kept there: the notice that pops up at the top left of the page also shows in the picture when that fills the screen or has its own window. |

Without a login, whoever reaches the address can do what these permissions allow:
control playback, look through folders, upload files, listen and watch. Set a login or switch
the remote control off in networks you do not trust.

### Linking a browser to an output

Under "Link this device" a browser picks an output and plays its sound itself, for
example a phone with headphones.

- It keeps in step with the film by itself.
- Its own volume, on top of the output's. Muting the output or changing its volume in
  the app applies to linked browsers too.
- A delay for the device, for headphones that sound late.
- The browser's own output device can be chosen where the browser allows it, which
  needs HTTPS.
- The output in the app shows how many browsers are linked.
- Mute and a test tone for the device itself.
- Works with files and with streams that have an end, not with live streams. The
  sound starts after a moment; the rest arrives while it plays.
- A symbol shows whether the device is linked, connecting, not linked, or linked without
  sound. After an interruption it links again by itself.

### Picture in the browser

Unless the permission is switched off, the remote control shows the film's picture and keeps
it in step.

- The left button above the picture moves it into a browser window of its own, for example
  for a projector. The tile with the plus opens more, up to four; not on phones. Each has
  controls, which work once control is taken. The cross on a tile closes its window.
- Controls lie over the picture and go while nothing moves. The frame button fills the screen. A phone turns the picture
  sideways where its browser allows that. A double-click does the same.
- The eye hides the picture on this device, which then does not load it. The browser
  remembers that.
- It works with files the browser itself can play, mostly `mp4`, `webm` and many `mkv`, and
  with streams and video pages that have an end. If it cannot show one, it says so, and the
  sound can still be linked.
- Of a direct stream the app fetches the picture first, with at most 720 lines. A live
  stream has no picture in the browser; the animation plays instead.

## Settings

- General: German or English, for the app and the remote control; light, dark or the same as
  the system, which each browser chooses for itself.
- Picture and sound: default resolution and sound quality of videos from the web, how many fetched
  videos are kept, how fast videos are fetched and browsers served, waveforms.
- Remote control with the settings above. For HTTPS the certificate is made by the app,
  or comes from your own PEM files (certificate and key), for example from Let's Encrypt.
- Programs: whether mpv (required) and yt-dlp (optional) are there, and in which version.
  If mpv is missing, the app says so at the top of the window. "Look now" asks whether a
  newer one is out; the app also asks at its start, with the same switch as for its own
  updates. "Source" chooses for each program which one runs: the one fetched by the app, a
  file of your own, or the one on the computer. Fetched by the app, "Download" puts it into
  the app's data folder, "Update" appears once a newer one was found and "Remove" takes it
  away again. On Linux the fetched mpv is an AppImage that brings all it needs. For yt-dlp also: a browser's cookies, and what runs JavaScript for YouTube.
- Log: what the app, mpv and yt-dlp report, to search and to export as a text file.
- Update: the version installed and right behind it whether it is the newest; the line
  below holds the buttons. The app asks GitHub at its start, which can be switched off, and on
  "Look now". "Install and restart" fetches the new version, checks its signature and
  installs it; nothing is ever installed without that button. Linux packages ask for the
  password. Previews (beta versions) are offered too if that is switched on. The
  programs above are laid out the same way.
- Experimental: whether the app offers to open copy-protected pages separately in the browser.
  They play there on their own; the app's outputs, offsets and volumes do not apply to them.
- About: what the app is, and the way to the project's page.
- What a setting does is explained behind the "i" next to it.

## REST interface

Almost everything above can also be done by scripts: the remote control is a
[REST interface](rest-api.md), and the page in the browser uses nothing else.

## Systems

- Windows 10 and 11, on Intel/AMD (x64) and ARM64. mpv is fetched by the app on request.
- Linux on Intel/AMD (x64) and ARM64, as `.deb`, `.rpm` and AppImage. It needs the `mpv`
  package; `yt-dlp` is optional and can be fetched by the app.
