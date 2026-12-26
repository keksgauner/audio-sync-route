# REST API

The app can be controlled in the local network: through the remote control in the browser
or directly through this API, for example from scripts.

## Switching it on

Under "Settings", tick the box at "Remote control on the network". The app then shows
the address, for example `http://192.168.178.35:7420/`. A click on it opens it in the
browser of the computer. Address and port can be set there: "All networks",
a particular address of the computer or "This computer only"; the port is 7420 as long as
no other is chosen (1024 to 65535 are possible).
The setting is kept across restarts.

**HTTPS** is on unless it is switched off. The app issues the certificate itself, so every
browser warns when opening it for the first time; `curl` needs `-k`. Anyone who then still calls `http://` is
redirected.

**The login** is optional (HTTP Basic, `curl -u name:password`). If it is on,
everything answers with 401 without a valid login. Without HTTPS the password travels
through the network unencrypted.

**Without a login the following applies:** anyone who reaches the port can control playback and
list folder contents (folders and media files, no file contents). The API is
on by default: set a login or switch it off in networks you do not trust, and
do not forward the port to the internet.

Calls that change something are rejected (403) if they come from a foreign web page
in the browser. Scripts and `curl` are not affected by this.

In the settings the computer can keep control to itself (`allowControl` in the state).
Then every call except `GET` is rejected with 403.

After HTTPS was switched on or off, calls to the old kind of address get a redirect (307)
to the new one.

## Basics

- Data goes there and back as JSON.
- Outputs are counted from `0`: output 1 has the number `0`, output 2 the number `1`
  and so on. There are at least 2 and at most 8 outputs.
- One output is the main track: it sets the pace and shows the picture, the
  others follow it. At the start this is output 1; which one it is, is in the
  state under `master`.
- Almost all calls answer with the complete state (see below).
- Errors come with a fitting status code and `{"error": "text"}`, the text in the
  language of the app (`language` in the state):
  400 faulty input, 401 login missing or wrong (without text), 403 foreign web page or control not allowed, 404 unknown address or output,
  422 cannot be carried out (e.g. no file loaded), 500 problem with mpv.

## Calls

| Method | Address | Body | Effect |
| --- | --- | --- | --- |
| GET | `/api/state` | – | Read the state |
| GET | `/api/devices` | – | List the output devices |
| POST | `/api/devices/test` | `{"name": "auto", "melody": 0}` | Test melody on a device; `melody` (0 to 7, optional) picks one of eight, usually the number of the output. 422 if the device cannot be opened |
| GET | `/api/slots/{n}/waveform` | – | Waveform of what the output plays (see below) |
| GET | `/api/clock` | – | Playback position at this moment: `{"playing": true, "position": 12.34, "speed": 1.0}`. The state gives only the position of the last measurement. With `?slot=1&browser=id` the caller counts as linked for four seconds |
| GET | `/api/slots/{n}/listen` | – | Sound of what the output plays, as a file for a browser (see "Listening") |
| GET | `/api/listen/{file}` | – | The audio file (WAV). Understands `Range`, so that the browser can seek |
| PUT | `/api/slots/{n}/file` | `{"path": "/path/film.mkv"}` | Load a file or stream into an output; `path` is a path or a stream address (`https://…`) |
| DELETE | `/api/slots/{n}/file` | – | Empty the output |
| PATCH | `/api/slots/{n}` | any of `track`, `device`, `volume`, `muted`, `remoteOnly`, `offsetMs`, `name` | Audio track, device, volume (0 to 100), mute, remote only, offset in milliseconds, name (at most 40 characters; empty gives the output its number back) |
| POST | `/api/slots` | – or `{"empty": true}` | Add an output; it takes over the source of the main track with an audio track that is still free, with `empty` it stays empty |
| POST | `/api/slots/{n}/move` | `{"to": 1}` | Move an output to another place; the ones in between move up. The main track stays the main track, wherever it moves |
| PUT | `/api/master` | `{"slot": 1}` | Make an output the main track. The offset of all outputs is recalculated relative to it, so that everything sounds as before |
| DELETE | `/api/slots/{n}` | – | Remove an output; later ones move up. Not for the main track (422) |
| PUT | `/api/language` | `{"language": "en"}` | Language of the interface and of the messages: `de` or `en`. Applies to the window and all browsers. As with the picture, only the choice from the settings of the app is remembered |
| PUT | `/api/waveform` | `{"show": true}` | Switch waveforms in the clips on or off; at the start they are off. As with the picture, only the choice from the settings of the app is remembered |
| PUT | `/api/video` | `{"show": false}` | Show or hide the picture. The app remembers only the choice from its own settings, not the one made through this address |
| POST | `/api/play` | – | Start playback |
| POST | `/api/pause` | – | Pause |
| POST | `/api/stop` | – | Pause and go to the beginning |
| POST | `/api/seek` | `{"seconds": 754.5}` | Seek to a position |
| POST | `/api/skip` | `{"seconds": -10}` | Skip forward or back by that many seconds |
| PUT | `/api/volume` | `{"volume": 60}` | General volume (0 to 100) for all outputs, in addition to their own |
| PUT | `/api/speed` | `{"speed": 1.5}` | Speed for all outputs, 0.25 to 4; 1 is normal |
| PUT | `/api/quality` | `{"maxHeight": 1440, "maxSound": 128}` | Either or both. `maxSound`: the most kbit/s the sound of videos fetched from now on may have, `null` for the best. `maxHeight`: the most lines the picture of a fetched video may have, `null` for the best there is. If one plays, the answer comes once the other picture has taken over; `DELETE /api/download` gives up. Not kept over a restart when set here |
| POST | `/api/reset` | – | Back to how the app starts: nothing loaded, one output with its first settings, general volume 100. The app's settings stay |
| POST | `/api/pool` | `{"sources": ["/film.mkv", "https://…"]}` | Add files and addresses to the pool; one that is there already is not added again |
| POST | `/api/pool/upload?name=ton.mp3` | the file itself | Send a file into the pool. Needs `Content-Length`, and must be allowed on the computer (`allowUpload` in the state), otherwise 403. Larger than `maxUpload` bytes: 413 |
| DELETE | `/api/pool/{id}` | – | Remove an entry, also from the queue and from the outputs that play it. An uploaded file is deleted |
| PATCH | `/api/pool/{id}` | `{"start": 10, "end": 95.5}` | Cut an entry: where it begins and ends, in seconds; a side left out or `null` is not cut. 422 if the end is not after the start |
| POST | `/api/pool/{id}/retry` | – | Try an entry again that failed or broke off. Outputs that play it open it anew and go on where they were; the answer comes once they have. Nothing happens if it is fine |
| PUT | `/api/pool/{id}/gain` | `{"gain": -3.5}` | Have an entry play louder or quieter, in dB from -24 to 24, at once on the outputs that play it |
| GET | `/api/pool/{id}/waveform` | – | The waveform of the entry's first audio track, as for an output |
| POST | `/api/next` | – | Go on with the next title of the queue now; the state tells once it plays. Nothing happens if the queue is empty |
| PUT | `/api/queue` | `{"items": [2, 5]}` | Set which entries of the pool play after the current title, in this order; 404 for an unknown id, 422 for one without an end |
| POST | `/api/playlist` | `{"address": "https://…", "limit": 50}` | The addresses of the videos in a playlist as `{"entries": […]}`, at most `limit` (1 to 200, 50 if left out); empty for anything else |
| PUT | `/api/slots/{n}/pool` | `{"item": 3, "track": 2}` | Let an output play an entry of the pool; without `track` one that no other output plays. 404 if the entry is not `ready` |
| DELETE | `/api/download` | – | Give up opening a video that is still being fetched |
| POST | `/api/pictures` | – | Open one more window with the film's picture at the computer, for a further projector. Needs a file or a fetched video with a picture on the main track; at most four (422 otherwise) |
| DELETE | `/api/pictures/{id}` | – | Close the further picture window with this number (`id` from `pictures` in the state) |
| GET | `/api/picture` | – | The film of the main track as a file, for a video element (see "Picture in the browser"). Understands `Range`. 404 if there is none or it is not allowed |
| GET | `/api/picture/status` | – | Whether that picture is there (see "Picture in the browser") |
| GET | `/api/files?path=/path` | – | List a folder; without `path` the home folder |

Positive offset: the output plays later than the main track. Negative offset: it
plays earlier. The main track itself has no offset (422).

## Waveform

The waveform of a file is computed in the background. The response has a field
`status`:

- `{"status": "pending"}`: It is still being computed; ask again later.
- `{"status": "none"}`: There is none: for a stream that is not `fetched`, an empty output or
  as long as waveforms are switched off (`showWaveform` in the state).
- `{"status": "ready", "bucketMs": 25, "peaks": "…"}`: `peaks` is Base64 with one byte
  per piece of `bucketMs` milliseconds, from `0` (silent) to `255` (full level).

## Listening

A browser on the remote control can link itself to an output and play its sound
itself. The file contains the sound at full volume; the browser itself applies `volume` and `muted` of the output
and the general volume. This must
be allowed on the computer in the settings (`allowListening` in the state); it cannot be switched on through the
REST API. It works with files and with streams that have an end, not with live streams.

`GET /api/slots/{n}/listen` answers with a field `status`:

- `{"status": "pending"}`: Nothing of the file is there yet; ask again.
- `{"status": "none"}`: There is no sound: not allowed, a live stream, nothing loaded, or it could not be
  prepared. A failed one is tried again after ten seconds at the earliest.
- `{"status": "ready", "file": "….wav"}`: The file is at `/api/listen/….wav`.
  Its end may still be on its way: the answer then goes on as soon as it is written.

The file begins at the start of the source. The position that should be heard right now is
`position` from `/api/clock` minus `offsetMs` of the output.

## Picture in the browser

The page shows the film's picture in a silent video element that plays `/api/picture`
and follows `/api/clock`. This has to be allowed on the computer in the settings
(`allowPicture` in the state); it cannot be switched on through the interface. It works
for files ending in `mp4`, `m4v`, `webm`, `mkv` or `mov` whose picture the browser can
decode, and for `http` and `https` streams that have an end, not while the picture is
switched off.

The picture of a stream that is not `fetched` is fetched first. `GET /api/picture/status` starts that and
answers with a field `status`: `pending` (ask again; without anyone asking for a minute
and a half it is given up), `ready` (`/api/picture` has it) or `none`. For files it says
`ready` or `none` at once.

## State

```json
{
  "slots": [
    {
      "name": null,
      "path": "/filme/film.mkv",
      "fileName": "film.mkv",
      "isStream": false,
      "fetched": false,
      "live": false,
      "tracks": [
        { "id": 1, "lang": "deu", "title": "Deutsch", "codec": "ac3", "channels": 6, "sampleRate": 48000, "bitrate": 448000 },
        { "id": 2, "lang": "eng", "title": null, "codec": "dts", "channels": 6, "sampleRate": 48000, "bitrate": null }
      ],
      "track": 1,
      "device": "auto",
      "volume": 100,
      "muted": false,
      "remoteOnly": false,
      "linked": 0,
      "hasVideo": true,
      "height": null,
      "heights": [],
      "duration": 6312.4,
      "offsetMs": 0,
      "driftMs": null
    },
    { "…": "output 2 and further ones, same structure" }
  ],
  "master": 0,
  "volume": 100,
  "playing": true,
  "position": 754.5,
  "speed": 1.0,
  "maxHeight": 1080,
  "maxSound": null,
  "duration": 6312.4,
  "live": false,
  "showVideo": true,
  "showWaveform": false,
  "language": "de",
  "allowListening": false,
  "allowPicture": false,
  "allowControl": true,
  "allowUpload": false,
  "maxUpload": 10000000000,
  "queue": [],
  "pool": [
    {
      "id": 1,
      "path": "/filme/film.mkv",
      "fileName": "film.mkv",
      "isStream": false,
      "uploaded": false,
      "status": "ready",
      "error": null,
      "tracks": [{ "…": "as in an output" }],
      "duration": 6312.4,
      "hasVideo": true,
      "fetched": null,
      "gain": 0,
      "picture": { "width": 1920, "height": 1080, "fps": 23.976, "codec": "h264" },
      "fileSize": 4210000000
    }
  ],
  "download": null,
  "pictures": [],
  "notice": null
}
```

- `master`: number of the main track in `slots`.
- `pictures`: the further picture windows that are open, each with its `id` and `driftMs`,
  how far it currently is from the film.
- `volume` (outside of `slots`): general volume for all outputs.
- `name`: name that the user has given the output, otherwise `null`.
- `position`, `duration`: seconds on the timeline of the main track.
- `path`, `fileName`, `isStream`: path of the file or address of the stream, a short
  name for display and whether it is a stream. Allowed are `http`, `https`, `rtsp`,
  `rtsps`, `rtmp`, `rtmps`, `rtp`, `udp`, `srt`, `mms` and `mmsh`; everything else is
  rejected with 422.
- `fetched`: the app fetches the video from its address once for all outputs and browsers.
- `height`, `heights`: lines of a fetched video's picture, and those the site offers;
  `null` and empty for anything else.
- `speed`: how fast everything plays; always 1 while the main track is live.
- `maxSound`: the most kbit/s the sound of a fetched video may have, `null` for the best.
- `maxHeight`: the most lines the picture of a fetched video may have, `null` for the best.
- `pool`: what there is to play. `status` is `loading` (tracks not known yet), `ready` or
  `failed` (`error` says why). With `ready`, `error` says why it broke off while it played.
  `uploaded` marks files sent by a browser. `fetched` is the percent of a site's video that
  the app has downloaded, 100 once it is whole and `null` for everything else.
  `gain` is how much louder it plays, in dB; an output has it as well.
  `picture` and `fileSize` (bytes) are `null` as long as they are not known.
- `download`: a video that is being fetched, otherwise `null`: `percent` (or `null`) and
  `waiting`, which says that opening still waits for it.
- `live` of an output: It plays a live stream.
- `live`: The main track plays a live stream. It has no fixed end, `duration`
  grows along.
- `remoteOnly`: The output can be heard only in linked browsers; `device` stays remembered for
  later.
- `linked`: How many browsers are currently linked to the output.
- `offsetMs`: offset of the output relative to the main track.
- `driftMs`: measured deviation of the output from its target, `null` as long as it is not
  playing and always for the main track.
- `notice`: notice to the user, for example when the picture window was closed.
- `device`: device name from `/api/devices`; `auto` is the system default, `none` means: no
  sound on the computer. The output then runs along silently in time, for example for a browser that
  listens in. Every output except the first starts this way.
  Each device belongs to one output: 422 if another output plays on it. An output that
  is `remoteOnly` leaves its device to the others and has none if it was taken meanwhile.

## Example

```sh
BASE=http://192.168.178.35:7420
curl -X PUT   $BASE/api/slots/0/file -d '{"path":"/filme/film.mkv"}'
curl -X PUT   $BASE/api/slots/1/file -d '{"path":"/filme/film.mkv"}'
curl -X PATCH $BASE/api/slots/1 -d '{"track":2,"device":"pipewire/alsa_output.usb-headset"}'
curl -X POST  $BASE/api/slots                      # third output
curl -X PATCH $BASE/api/slots/2 -d '{"offsetMs":120}'
curl -X POST  $BASE/api/play
```
