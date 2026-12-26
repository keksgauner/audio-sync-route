//! The outputs and what keeps them together.
//!
//! Each output is its own mpv instance, because one mpv plays to one device.
//! One output is the main one, the master: it shows the picture and sets the
//! clock. At first that is output 1; the user can choose another. Every other
//! output follows the master's audio clock (see `sync`).

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Value, json};

use crate::downloads::{Download, DownloadState, Downloads};
use crate::error::{AppError, Result};
use crate::growing::{self, Content};
use crate::lang::Lang;
use crate::links::Links;
use crate::listen::{ListenState, Listening, fetched_type};
use crate::log;
use crate::mpv::process::{Mpv, fetched_args, locate_binary, runtime_dir, stream_args};
use crate::mpv::protocol::{
    AUTO_DEVICE, AudioTrack, NO_DEVICE, OutputDevice, has_video, mpv_device, parse_audio_tracks,
    parse_devices, picture_format,
};
use crate::pool::{Contents, Look, Pool, PoolItem};
use crate::setup::{OutputSetup, Setup};
use crate::source::Source;
use crate::sync::{Correction, SEEK_LEAD, correction, follower_active, follower_target};
use crate::waveform::{WaveformState, Waveforms};

/// The output that is the main one until another is chosen: it sets the
/// clock and shows the picture.
pub const MASTER: usize = 0;
/// The first output that follows it then.
pub const FOLLOWER: usize = 1;
/// Longest name an output can be given, in characters.
pub const MAX_NAME_CHARS: usize = 40;
/// The app always has at least this many outputs.
pub const MIN_SLOTS: usize = 1;
pub const MAX_SLOTS: usize = 8;

/// How often the follower is checked against the master.
const TICK: Duration = Duration::from_millis(100);
/// After a seek the follower's clock is unreliable for this long.
const SETTLE: Duration = Duration::from_millis(400);
/// A further window that takes longer for the next film catches up by itself.
const PICTURE_CHANGE_TIMEOUT: Duration = Duration::from_secs(3);
const LOAD_TIMEOUT: Duration = Duration::from_secs(20);
/// Streams may need a moment for the connection and the first data.
const STREAM_LOAD_TIMEOUT: Duration = Duration::from_secs(30);
/// A stream whose length grows by more than this after loading is live.
const LIVE_GROWTH: f64 = 0.5;
/// At first mpv may only guess the length of a stream; for this long after the
/// first look a longer one is a better guess.
const LENGTH_SETTLES: Duration = Duration::from_secs(2);
const POLL: Duration = Duration::from_millis(30);
/// Largest offset in either direction, in ms (one day): far more than any file is long.
const MAX_OFFSET_MS: f64 = 86_400_000.0;
// Notes of the test melodies, in Hz.
const A3: f64 = 220.00;
const C4: f64 = 261.63;
const D4: f64 = 293.66;
const E4: f64 = 329.63;
const G4: f64 = 392.00;
const A4: f64 = 440.00;
const C5: f64 = 523.25;

/// One short melody per output, so that several outputs can be told apart by
/// ear. All stay in a low, soft register and on one pentatonic scale, so none
/// of them sounds wrong or sharp.
const TEST_MELODIES: [&[f64]; MAX_SLOTS] = [
    &[C4, E4, G4],
    &[G4, E4, C4],
    &[C4, G4, C5],
    &[A4, G4, E4, D4],
    &[E4, G4, E4, C4],
    &[D4, E4, G4, A4],
    &[G4, C5, G4],
    &[A3, C4, E4, A4],
];
/// Seconds from one note to the next.
const TEST_NOTE_STEP: f64 = 0.24;
/// How long each note rings, in seconds.
const TEST_NOTE_LENGTH: f64 = 0.9;
/// Loudness of a single note, 1.0 being full scale.
const TEST_LEVEL: f64 = 0.16;

/// An mpv source that synthesises a test melody. Each note swells in gently
/// and dies away like a soft chime; a quiet octave above the tone keeps it
/// audible on small speakers.
fn test_melody(index: usize) -> String {
    let melody = TEST_MELODIES[index % TEST_MELODIES.len()];
    let notes: Vec<String> = melody
        .iter()
        .enumerate()
        .map(|(position, frequency)| {
            let start = position as f64 * TEST_NOTE_STEP;
            let end = start + TEST_NOTE_LENGTH;
            let time = format!("(t-{start:.2})");
            format!(
                "between(t,{start:.2},{end:.2})*min(1,{time}*40)*exp(-4*{time})*(sin(2*PI*{frequency}*{time})+0.25*sin(4*PI*{frequency}*{time}))"
            )
        })
        .collect();
    let length = (melody.len() - 1) as f64 * TEST_NOTE_STEP + TEST_NOTE_LENGTH;
    format!(
        "av://lavfi:aevalsrc='{TEST_LEVEL}*({})':d={length:.2}:s=48000",
        notes.join("+")
    )
}

#[derive(Debug, Clone)]
pub struct MpvOptions {
    pub binary: PathBuf,
    /// Appended to every mpv start. Tests use it to run without picture and sound.
    pub extra_args: Vec<String>,
    /// A window of the app that the main output draws the picture into.
    /// Without one mpv opens a window of its own.
    pub video_window: Option<u64>,
    /// The yt-dlp mpv uses for pages of video sites. Without one, the one
    /// that came with mpv, else whatever mpv finds on the PATH.
    pub ytdl: Option<PathBuf>,
}

impl Default for MpvOptions {
    fn default() -> Self {
        Self {
            binary: locate_binary(),
            extra_args: Vec::new(),
            video_window: None,
            ytdl: None,
        }
    }
}

/// A new output's volume in percent. Not the top, so that one output can be
/// made louder than the others without turning those down.
pub const DEFAULT_VOLUME: f64 = 60.0;

struct Slot {
    /// A name the user gave this output; without one it is "Ausgabe n".
    name: Option<String>,
    source: Option<Source>,
    /// The video behind `source`, if the app fetches it itself. It is played
    /// like a file then.
    fetched: Option<Arc<Download>>,
    /// The address mpv ended up at: the first video, if `source` is a playlist.
    address: Option<String>,
    track: Option<i64>,
    device: String,
    /// 0..=100
    volume: f64,
    /// By how many dB what it plays is made louder, see `Pool::gain_of`.
    gain: f64,
    muted: bool,
    /// Heard in linked browsers only; `device` waits until this is off again.
    remote_only: bool,
    mpv: Option<Mpv>,
    tracks: Vec<AudioTrack>,
    has_video: bool,
    /// Seconds.
    duration: Option<f64>,
    /// mpv's time at the start of what this instance has loaded. Files start
    /// at 0; streams keep their own timestamps, so that two instances that
    /// joined a live stream at different moments still agree on the time.
    start: f64,
    /// mpv's time at this output's timeline zero. Its own `start`, or the
    /// main output's if both play the same stream.
    base: f64,
    /// A stream without a fixed end; its length keeps growing.
    live: bool,
    /// When its length was first looked at after loading.
    length_since: Option<Instant>,
    /// The playback speed last sent to mpv.
    speed: f64,
    /// Delay relative to the main output in ms; negative plays earlier. Zero for the main output.
    offset_ms: f64,
    /// How far this output currently is from where it should be, in ms.
    drift_ms: Option<f64>,
    /// After a seek this output's clock is unreliable until then.
    settle_until: Instant,
}

impl Slot {
    fn new() -> Self {
        Self {
            name: None,
            source: None,
            fetched: None,
            address: None,
            track: None,
            // Nothing sounds anywhere until a device is chosen for it.
            device: NO_DEVICE.to_string(),
            volume: DEFAULT_VOLUME,
            gain: 0.0,
            muted: false,
            remote_only: false,
            mpv: None,
            tracks: Vec::new(),
            has_video: false,
            duration: None,
            start: 0.0,
            base: 0.0,
            live: false,
            length_since: None,
            speed: 1.0,
            offset_ms: 0.0,
            drift_ms: None,
            settle_until: Instant::now(),
        }
    }

    fn unload(&mut self) {
        self.mpv = None;
        self.tracks.clear();
        self.has_video = false;
        self.duration = None;
        self.start = 0.0;
        self.base = 0.0;
        self.live = false;
        self.speed = 1.0;
        self.drift_ms = None;
    }

    /// The volume for mpv: the output's own share of the general one, both in
    /// percent. mpv's curve is a power, so the shares simply multiply. It is
    /// the third power: 60 dB are a factor of ten.
    fn mpv_volume(&self, general: f64) -> f64 {
        self.volume * general / 100.0 * 10_f64.powf(self.gain / 60.0)
    }

    /// What mpv plays on right now.
    fn mpv_device(&self) -> &str {
        mpv_device(if self.remote_only {
            NO_DEVICE
        } else {
            &self.device
        })
    }

    /// Whether it plays from the network, with all that comes with it. Not so
    /// for a video the app fetches.
    fn is_stream(&self) -> bool {
        self.fetched.is_none() && self.source.as_ref().is_some_and(Source::is_stream)
    }

    /// What to call this output in a message; `index` is its place in the list.
    fn label(&self, index: usize, lang: Lang) -> String {
        self.name
            .clone()
            .unwrap_or_else(|| format!("{} {}", lang.pick("Ausgabe", "Output"), index + 1))
    }

    /// Lets its mpv play at `speed`, if there is one.
    fn set_pace(&mut self, speed: f64) -> Result<()> {
        match self.mpv.as_mut() {
            Some(mpv) => set_speed(mpv, &mut self.speed, speed),
            None => Ok(()),
        }
    }

    /// How far this instance's own start lies after its timeline zero.
    fn shift(&self) -> f64 {
        self.start - self.base
    }

    /// Whether `target` on this output's timeline lies inside what it has loaded.
    fn covers(&self, target: f64) -> bool {
        follower_active(target - self.shift(), self.duration.unwrap_or(0.0))
    }

    /// Streams report their length late, and live streams keep growing.
    fn refresh_duration(&mut self) {
        if !self.is_stream() {
            return;
        }
        let Some(mpv) = self.mpv.as_mut() else {
            return;
        };
        if let Ok(Some(duration)) = mpv.get_f64("duration") {
            self.note_duration(duration, Instant::now());
        }
    }

    fn note_duration(&mut self, duration: f64, now: Instant) {
        let since = *self.length_since.get_or_insert(now);
        let known = self.duration.unwrap_or(0.0);
        if duration > known + LIVE_GROWTH && now >= since + LENGTH_SETTLES {
            self.live = true;
        }
        if duration > known {
            self.duration = Some(duration);
        }
    }

    fn state(&self) -> SlotState {
        SlotState {
            name: self.name.clone(),
            path: self.source.as_ref().map(Source::text),
            file_name: self
                .fetched
                .as_ref()
                .and_then(|video| video.title.clone())
                .or_else(|| self.source.as_ref().map(Source::name)),
            is_stream: self.source.as_ref().is_some_and(Source::is_stream),
            fetched: self.fetched.is_some(),
            live: self.live,
            address: self.address.clone(),
            tracks: self.tracks.clone(),
            track: self.track,
            device: self.device.clone(),
            volume: self.volume,
            gain: self.gain,
            muted: self.muted,
            remote_only: self.remote_only,
            linked: 0,
            has_video: self.has_video,
            height: self.fetched.as_ref().and_then(|video| video.height),
            heights: self
                .fetched
                .as_ref()
                .and_then(|video| video.heights.clone())
                .unwrap_or_default(),
            video: self.fetched.clone(),
            duration: self.duration,
            offset_ms: self.offset_ms,
            drift_ms: self.drift_ms,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SlotState {
    /// The name the user gave this output, if any.
    pub name: Option<String>,
    /// The file's path or the stream's address.
    pub path: Option<String>,
    /// A short name for display.
    pub file_name: Option<String>,
    /// It comes from an address.
    pub is_stream: bool,
    /// The app fetches it from that address once for all, and it plays like a file.
    pub fetched: bool,
    /// A stream without a fixed end.
    pub live: bool,
    /// For a stream the address mpv ended up at, see `Slot::address`.
    #[serde(skip)]
    pub address: Option<String>,
    pub tracks: Vec<AudioTrack>,
    pub track: Option<i64>,
    pub device: String,
    pub volume: f64,
    /// By how many dB what it plays is made louder, as set in the pool.
    pub gain: f64,
    pub muted: bool,
    /// Heard in linked browsers only, whatever `device` says.
    pub remote_only: bool,
    /// How many browsers are linked to this output right now.
    pub linked: usize,
    pub has_video: bool,
    /// Lines of a fetched video's picture, and those the site offers from low
    /// to high. Not known of anything else.
    pub height: Option<u32>,
    pub heights: Vec<u32>,
    /// The fetched video itself.
    #[serde(skip)]
    pub video: Option<Arc<Download>>,
    pub duration: Option<f64>,
    /// Delay relative to the main output in ms; negative plays earlier.
    pub offset_ms: f64,
    /// How far this output currently is from where it should be, in ms.
    pub drift_ms: Option<f64>,
}

impl SlotState {
    /// The address of the stream this output plays, if it can be fetched for a
    /// browser: a live one has no end.
    fn finite_stream(&self) -> Option<&str> {
        let ends = self.duration.is_some_and(|duration| duration > 0.0);
        if !self.is_stream || self.fetched || self.live || !ends {
            return None;
        }
        self.address.as_deref()
    }
}

/// Whether browsers can have the main output's picture; see `Player::browser_picture`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum BrowserPicture {
    /// There is none: not allowed, switched off, a live stream, no picture, or
    /// it could not be fetched.
    None,
    /// The stream's picture is being fetched; ask again.
    Pending,
    Ready,
}

/// The clock never runs further than this past the last measurement, in seconds.
const MAX_CLOCK_AHEAD: f64 = 1.0;

/// The playback position right now; see `Player::clock`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Clock {
    pub playing: bool,
    /// Seconds on the main output's timeline.
    pub position: f64,
    /// Seconds the position moves in one second.
    pub speed: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerState {
    pub slots: Vec<SlotState>,
    /// Place of the main output in `slots`: it sets the clock and shows the picture.
    pub master: usize,
    /// The general volume, 0..=100, on top of each output's own.
    pub volume: f64,
    pub playing: bool,
    /// Seconds on the main output's timeline.
    pub position: f64,
    /// How fast everything plays; 1 is normal.
    pub speed: f64,
    /// The most lines the picture of a fetched video may have; `None` for the best there is.
    pub max_height: Option<u32>,
    /// The most kbit/s the sound of a fetched video may have, `None` for the best there is.
    pub max_sound: Option<u32>,
    pub duration: f64,
    /// The main output plays a live stream: no fixed end, `duration` grows.
    pub live: bool,
    pub show_video: bool,
    /// Whether the clips show the waveform of their audio track.
    pub show_waveform: bool,
    /// The language of the interface and of every message.
    pub language: Lang,
    /// Whether browsers on the remote control may play the sound themselves.
    pub allow_listening: bool,
    /// Whether browsers on the remote control may show the film's picture.
    pub allow_picture: bool,
    /// Whether browsers on the remote control may steer playback.
    pub allow_control: bool,
    /// Whether browsers on the remote control may send files to this machine.
    pub allow_upload: bool,
    /// The largest file a browser may send, in bytes; `None` for any size.
    pub max_upload: Option<u64>,
    /// What there is to play, each file and address once.
    pub pool: Vec<PoolItem>,
    /// The entries of the pool that play next, one after the other.
    pub queue: Vec<u32>,
    /// A video that is being fetched, if any.
    pub download: Option<DownloadState>,
    /// The further picture windows that are open.
    pub pictures: Vec<PictureState>,
    /// When `position` was true; the clock for listening browsers runs on from there.
    #[serde(skip)]
    pub measured_at: Instant,
    /// Something the user should know, e.g. that the player window was closed.
    pub notice: Option<String>,
}

/// The picture in or from the app is the first; further windows count on from it.
const FIRST_PICTURE: u32 = 2;
/// More picture windows than this are not opened.
pub const MAX_PICTURES: usize = 4;

/// A further window with the film's picture, for one more projector or
/// screen. It plays the main output's file without sound and follows its clock.
struct Picture {
    /// Tells the windows apart; the first further one is 2.
    id: u32,
    mpv: Mpv,
    /// Lies on the disk for as long as the window is open.
    _script: Option<PictureScript>,
    speed: f64,
    drift_ms: Option<f64>,
    settle_until: Instant,
}

/// The controls of a further window as a file, which is all mpv takes.
struct PictureScript(PathBuf);

impl PictureScript {
    fn write() -> std::io::Result<Self> {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let number = COUNTER.fetch_add(1, Ordering::Relaxed);
        let name = format!("audio-sync-route-{}-{number}.lua", std::process::id());
        let path = runtime_dir().join(name);
        // Only a new one: it must hold what is written here and nothing else.
        let mut file = std::fs::File::create_new(&path)?;
        let script = Self(path);
        file.write_all(include_bytes!("mpv/picture.lua"))?;
        Ok(script)
    }
}

impl Drop for PictureScript {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

impl Picture {
    /// Leaves the window open with nothing in it.
    fn blank(&mut self) {
        let _ = self.mpv.command(&[json!("stop")]);
        let _ = self.mpv.set("speed", 1.0);
        self.speed = 1.0;
        self.drift_ms = None;
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PictureState {
    pub id: u32,
    /// How far this picture currently is from where it should be, in ms.
    pub drift_ms: Option<f64>,
}

struct Inner {
    pictures: Vec<Picture>,
    /// The number the next further picture window gets.
    next_picture: u32,
    links: Arc<Mutex<Links>>,
    options: MpvOptions,
    slots: Vec<Slot>,
    /// Place of the main output in `slots`.
    master: usize,
    /// 0..=100, on top of each output's own.
    volume: f64,
    show_video: bool,
    show_waveform: bool,
    language: Lang,
    allow_listening: bool,
    allow_picture: bool,
    allow_control: bool,
    allow_upload: bool,
    max_upload: Option<u64>,
    pool: Pool,
    /// The entries of the pool that play once the main output's title ends.
    queue: Vec<u32>,
    /// The main output has played since the last title began: only then does
    /// its end bring the next one.
    queue_armed: bool,
    /// The user wants the next title now, without waiting for the end.
    skips: bool,
    /// The main output stands at its end, or at the end its entry is cut to.
    ended: bool,
    /// It has just played up to where its entry is cut and is to stop there.
    cut: bool,
    downloads: Downloads,
    /// When `position` was set last.
    position_at: Instant,
    playing: bool,
    position: f64,
    /// The speed the user wants everything to play at; see `pace`.
    speed: f64,
    notice: Option<String>,
}

/// The output that plays on `device`, other than `except`. No device and
/// outputs heard in browsers only take none.
fn device_user(slots: &[Slot], device: &str, except: usize) -> Option<usize> {
    if device == NO_DEVICE {
        return None;
    }
    slots
        .iter()
        .enumerate()
        .position(|(index, slot)| index != except && !slot.remote_only && slot.device == device)
}

fn set_speed(mpv: &mut Mpv, current: &mut f64, speed: f64) -> Result<()> {
    if (*current - speed).abs() > 1e-6 {
        mpv.set("speed", speed)?;
        *current = speed;
    }
    Ok(())
}

/// Sends `loadfile` and waits for mpv to say how it went. Gives the file's
/// length in seconds, or `None` if the file did not load.
fn load_file(mpv: &mut Mpv, source: &str, timeout: Duration) -> Result<Option<f64>> {
    load_file_unless(mpv, source, timeout, &|| false)
}

/// Like `load_file`, but gives up as soon as `stopped` says so.
fn load_file_unless(
    mpv: &mut Mpv,
    source: &str,
    timeout: Duration,
    stopped: &dyn Fn() -> bool,
) -> Result<Option<f64>> {
    const STEP: Duration = Duration::from_millis(100);
    mpv.command(&[json!("loadfile"), json!(source)])?;
    let deadline = Instant::now() + timeout;
    let event = loop {
        let event = mpv.wait_for_event(&["file-loaded", "end-file"], STEP)?;
        if event.is_some() || Instant::now() > deadline {
            break event;
        }
        if stopped() {
            return Err(AppError::Cancelled);
        }
    };
    if event.as_deref() != Some("file-loaded") {
        return Ok(None);
    }
    // Out of a list only the first entry is played; without this mpv would go
    // on to the next at its end.
    mpv.command(&[json!("playlist-clear")])?;
    // The length follows the event by a moment at most.
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if let Some(duration) = mpv.get_f64("duration")? {
            return Ok(Some(duration));
        }
        if Instant::now() > deadline {
            return Ok(Some(0.0));
        }
        thread::sleep(POLL);
    }
}

/// Opens a video the app fetches in `mpv`; gives its length in seconds.
fn open_fetched(
    mpv: &mut Mpv,
    downloads: &Downloads,
    download: &Download,
    picture: bool,
    stopped: &dyn Fn() -> bool,
) -> Result<Option<f64>> {
    let (first, further) = download.files(picture);
    let location = downloads.location(first)?;
    let Some(duration) = load_file_unless(mpv, &location, STREAM_LOAD_TIMEOUT, stopped)? else {
        return Ok(None);
    };
    for part in further {
        let location = downloads.location(part)?;
        let lang = part.lang.clone().unwrap_or_default();
        mpv.command(&[
            json!("audio-add"),
            json!(location),
            json!("auto"),
            json!(""),
            json!(lang),
        ])?;
    }
    Ok(Some(duration))
}

/// Whether a server names a radio station with this header (Icecast, Shoutcast).
fn is_radio_header(key: &str) -> bool {
    matches!(
        key.to_ascii_lowercase().as_str(),
        "icy-name" | "icy-br" | "icy-genre" | "icy-title"
    )
}

/// What the source open in `mpv` holds, `video` being the one behind it.
fn read_contents(mpv: &mut Mpv, duration: f64, video: Option<&Arc<Download>>) -> Result<Contents> {
    let track_list = mpv.get("track-list")?.unwrap_or(Value::Null);
    let mut tracks = parse_audio_tracks(&track_list);
    if let Some(video) = video {
        // The first file's own language is not always written into it.
        for track in &mut tracks {
            if let Some((part, _)) = video.sound(track.id)
                && track.lang.is_none()
            {
                track.lang.clone_from(&part.lang);
            }
        }
    }
    // A radio says so in its headers. Other live streams show by their length,
    // which grows.
    let live = video.is_none()
        && mpv
            .get("metadata")?
            .and_then(|metadata| metadata.as_object().cloned())
            .is_some_and(|metadata| metadata.keys().any(|key| is_radio_header(key)));
    let file_size = if video.is_none() && !live {
        mpv.get("file-size")?.and_then(|size| size.as_u64())
    } else {
        None
    };
    Ok(Contents {
        picture: picture_format(&track_list),
        file_size,
        tracks,
        duration,
        live,
        has_video: video.map_or_else(|| has_video(&track_list), |video| video.has_video),
        video: video.cloned(),
    })
}

/// Finds out what is in a source, with a player that neither shows nor sounds.
fn look_into(
    binary: &Path,
    ytdl: Option<PathBuf>,
    downloads: &Downloads,
    source: &Source,
    stopped: &dyn Fn() -> bool,
) -> Result<Contents> {
    let video = match source {
        Source::Stream(url) => downloads.obtain(url, ytdl.clone())?,
        Source::File(_) => None,
    };
    let mut args = ["--vo=null", "--ao=null", "--audio-display=no"]
        .map(String::from)
        .to_vec();
    if video.is_some() {
        args.extend(fetched_args());
    } else if source.is_stream() {
        args.extend(stream_args(ytdl.as_deref()));
    }
    let mut mpv = Mpv::spawn(binary, &args)?;
    mpv.log_as("mpv pool".to_string());
    let opened = match (&video, source.is_stream()) {
        (Some(video), _) => open_fetched(&mut mpv, downloads, video, true, stopped)?,
        (None, true) => {
            load_file_unless(&mut mpv, &source.location(), STREAM_LOAD_TIMEOUT, stopped)?
        }
        (None, false) => load_file_unless(&mut mpv, &source.location(), LOAD_TIMEOUT, stopped)?,
    };
    let Some(duration) = opened else {
        return Err(failure(source));
    };
    let contents = read_contents(&mut mpv, duration, video.as_ref())?;
    if contents.tracks.is_empty() {
        return Err(AppError::NoAudio(source.name()));
    }
    Ok(contents)
}

/// Why a source did not open.
fn failure(source: &Source) -> AppError {
    if source.is_stream() {
        AppError::StreamFailed(source.name())
    } else {
        AppError::Unreadable(source.text())
    }
}

/// A time mpv reports, unless it lies well before the start of what is loaded.
/// Right after loading or a change of track mpv can say 0 for a moment, which
/// a stream with timestamps of its own never means.
fn plausible(reported: Option<f64>, start: f64) -> Option<f64> {
    const EARLY: f64 = 0.5;
    reported.filter(|time| *time >= start - EARLY)
}

/// As file managers count it.
const GIGABYTE: u64 = 1_000_000_000;

fn wait_seek(mpv: &mut Mpv) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(2);
    while mpv.get_bool("seeking")?.unwrap_or(false) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

/// The main output and the others, each with its place in the list.
fn split_main(slots: &mut [Slot], master: usize) -> Option<(&mut Slot, Vec<(usize, &mut Slot)>)> {
    if master >= slots.len() {
        return None;
    }
    let (before, rest) = slots.split_at_mut(master);
    let (main, after) = rest.split_first_mut()?;
    let followers = before
        .iter_mut()
        .enumerate()
        .chain(
            after
                .iter_mut()
                .enumerate()
                .map(|(index, slot)| (index + master + 1, slot)),
        )
        .collect();
    Some((main, followers))
}

/// Where the main output ends up when the output at `from` moves to `to`.
fn master_after_move(master: usize, from: usize, to: usize) -> usize {
    if master == from {
        to
    } else if from < master && to >= master {
        master - 1
    } else if from > master && to <= master {
        master + 1
    } else {
        master
    }
}

/// A name as it is kept: single spaces, not too long; `None` if nothing is left.
fn clean_name(name: &str) -> Option<String> {
    let name: String = name
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_NAME_CHARS)
        .collect();
    (!name.is_empty()).then_some(name)
}

/// Playback is no slower and no faster than this.
const SOUND_RATES: RangeInclusive<u32> = 32..=512;
const SPEEDS: RangeInclusive<f64> = 0.25..=4.0;
/// What a picture's height can be limited to, in lines.
const HEIGHTS: RangeInclusive<u32> = 144..=4320;

struct FollowOutcome {
    drift: Option<f64>,
    sought: bool,
}

/// One control step for the follower. `clock` is the property that tells
/// where it is: its sound for an output, its picture for a picture window.
/// `pace` is the speed everything plays at, `speed` the one last sent to it.
#[allow(clippy::too_many_arguments)]
fn follow(
    follower: &mut Mpv,
    clock: &str,
    speed: &mut f64,
    pace: f64,
    base: f64,
    active: bool,
    target: f64,
    settling: bool,
) -> Result<FollowOutcome> {
    let idle = FollowOutcome {
        drift: None,
        sought: false,
    };
    let paused = follower.get_bool("pause")?.unwrap_or(true);
    if !active {
        if !paused {
            follower.set("pause", true)?;
        }
        return Ok(idle);
    }
    if paused {
        // Joining in: after a pause, or once the offset has run out.
        set_speed(follower, speed, pace)?;
        follower.seek(base + target + SEEK_LEAD * pace)?;
        follower.set("pause", false)?;
        return Ok(FollowOutcome {
            drift: None,
            sought: true,
        });
    }
    if settling {
        return Ok(idle);
    }
    let Some(position) = follower.get_f64(clock)? else {
        return Ok(idle);
    };
    let position = position - base;
    match correction(position, target, pace) {
        Correction::Speed(wanted) => {
            set_speed(follower, speed, wanted)?;
            Ok(FollowOutcome {
                drift: Some((position - target) / pace),
                sought: false,
            })
        }
        Correction::Seek(to) => {
            set_speed(follower, speed, pace)?;
            follower.seek(base + to)?;
            Ok(FollowOutcome {
                drift: None,
                sought: true,
            })
        }
    }
}

impl Inner {
    fn check_slot(&self, index: usize) -> Result<()> {
        if index < self.slots.len() {
            Ok(())
        } else {
            Err(AppError::BadSlot(index))
        }
    }

    fn spawn_args(&self, index: usize, source: &Source, fetched: bool) -> Vec<String> {
        let slot = &self.slots[index];
        // The file of a fetched picture has no sound of its own: without any track
        // mpv would turn it away. Switched off, the picture goes once it is open.
        let video = index == self.master && (self.show_video || fetched);
        let mut args = vec![
            format!("--audio-device={}", slot.mpv_device()),
            // Room for what is made louder in the pool.
            "--volume-max=1000".to_string(),
            format!("--volume={}", slot.mpv_volume(self.volume)),
            format!("--mute={}", if slot.muted { "yes" } else { "no" }),
            format!("--vid={}", if video { "auto" } else { "no" }),
            // Cover art must not open a window.
            "--audio-display=no".to_string(),
            format!(
                "--title=Video Audio Sync Route – {}",
                self.language.pick("Bild", "Picture")
            ),
        ];
        if let Some(window) = self.options.video_window.filter(|_| index == self.master) {
            args.push(format!("--wid={window}"));
            // Inside the app its own controls apply; mpv's would compete with them.
            args.extend(
                [
                    "--osc=no",
                    "--input-default-bindings=no",
                    "--input-vo-keyboard=no",
                    // mpv must not take the mouse: the wheel over the picture scrolls the app.
                    "--input-cursor=no",
                    "--cursor-autohide=no",
                ]
                .map(String::from),
            );
        }
        if fetched {
            args.extend(fetched_args());
        } else if source.is_stream() {
            // Keep the stream's own timestamps, see `Slot::start`.
            args.push("--rebase-start-time=no".to_string());
            args.extend(stream_args(self.options.ytdl.as_deref()));
        }
        args.extend(self.options.extra_args.iter().cloned());
        args
    }

    /// Sets every output's timeline zero. Outputs on the same stream as the
    /// main one share its zero; all others count from their own start.
    fn rebase(&mut self) {
        let master_start = self.slots[self.master].start;
        let master_source = self.slots[self.master].source.clone();
        for slot in &mut self.slots {
            slot.base = if slot.is_stream() && slot.source == master_source {
                master_start
            } else {
                slot.start
            };
        }
    }

    fn pause_all(&mut self) {
        for picture in &mut self.pictures {
            let _ = picture.mpv.set("pause", true);
            picture.drift_ms = None;
        }
        for slot in &mut self.slots {
            if let Some(mpv) = slot.mpv.as_mut() {
                let _ = mpv.set("pause", true);
            }
            slot.drift_ms = None;
        }
        self.playing = false;
    }

    /// Track to start with: one that no other output playing the same file uses
    /// yet, so a film's languages spread across the outputs by themselves.
    /// `preferred` is mpv's own pick; it wins while it is free, because on
    /// video portals the first track listed is often the poorest quality.
    fn default_track(
        &self,
        index: usize,
        source: &Source,
        tracks: &[AudioTrack],
        preferred: Option<i64>,
    ) -> Option<i64> {
        let taken: Vec<i64> = self
            .slots
            .iter()
            .enumerate()
            .filter(|(other, slot)| *other != index && slot.source.as_ref() == Some(source))
            .filter_map(|(_, slot)| slot.track)
            .collect();
        let known = |id: &i64| tracks.iter().any(|t| t.id == *id);
        preferred
            .filter(|id| known(id) && !taken.contains(id))
            .or_else(|| tracks.iter().map(|t| t.id).find(|id| !taken.contains(id)))
            .or_else(|| preferred.filter(known))
            .or_else(|| tracks.first().map(|t| t.id))
    }

    /// Loads a source into an output. A player that answered too late, which
    /// can happen on the first start with a picture, gets a second try.
    fn load(&mut self, index: usize, source: &Source, wanted_track: Option<i64>) -> Result<()> {
        self.check_slot(index)?;
        // The old choice must not count as taken when the same output reloads.
        let track = self.slots[index].track.take();
        let gain = self.slots[index].gain;
        self.slots[index].gain = self.pool.gain_of(source);
        let mut outcome = self.load_once(index, source, wanted_track);
        if let Err(AppError::Ipc(error)) = &outcome {
            log::warning("player", format!("opening once more after: {error}"));
            outcome = self.load_once(index, source, wanted_track);
        }
        if outcome.is_err() {
            // The output goes on with what it had.
            self.slots[index].track = track;
            self.slots[index].gain = gain;
        }
        outcome
    }

    fn load_once(
        &mut self,
        index: usize,
        source: &Source,
        wanted_track: Option<i64>,
    ) -> Result<()> {
        self.pause_all();
        let shown = source.name();
        let timeout = if source.is_stream() {
            STREAM_LOAD_TIMEOUT
        } else {
            LOAD_TIMEOUT
        };
        let fetched = match source {
            Source::Stream(url) => self.downloads.known(url),
            Source::File(_) => None,
        };
        let is_stream = source.is_stream() && fetched.is_none();
        log::info(
            "player",
            format!(
                "output {} opens {}{}",
                index + 1,
                source.text(),
                if fetched.is_some() { " (fetched)" } else { "" }
            ),
        );
        let args = self.spawn_args(index, source, fetched.is_some());
        let mut mpv = Mpv::spawn(&self.options.binary, &args)?;
        mpv.log_as(format!("mpv {}", index + 1));
        let opened = match &fetched {
            Some(download) => {
                let picture = index == self.master;
                open_fetched(&mut mpv, &self.downloads, download, picture, &|| false)?
            }
            None => load_file(&mut mpv, &source.location(), timeout)?,
        };
        let Some(duration) = opened else {
            return Err(failure(source));
        };
        let start = if is_stream {
            mpv.get_f64("demuxer-start-time")?.unwrap_or(0.0)
        } else {
            0.0
        };
        let address = if is_stream {
            let path = mpv.get("path")?;
            path.and_then(|path| Source::parse(path.as_str()?).ok())
                .filter(Source::is_stream)
                .map(|source| source.location())
        } else {
            None
        };
        let contents = read_contents(&mut mpv, duration, fetched.as_ref())?;
        let preferred = mpv.get("aid")?.and_then(|id| id.as_i64());
        let track = wanted_track
            .filter(|id| contents.tracks.iter().any(|t| t.id == *id))
            .or_else(|| self.default_track(index, source, &contents.tracks, preferred));
        let Some(track) = track else {
            return Err(AppError::NoAudio(shown));
        };
        mpv.set("aid", track)?;
        if !self.show_video {
            mpv.set("vid", "no")?;
        }
        mpv.set("pause", true)?;

        let slot = &mut self.slots[index];
        slot.source = Some(source.clone());
        slot.address = address;
        slot.track = Some(track);
        slot.has_video = contents.has_video;
        slot.fetched = fetched;
        slot.tracks.clone_from(&contents.tracks);
        slot.duration = Some(duration);
        slot.start = start;
        slot.live = contents.live;
        slot.length_since = None;
        slot.speed = 1.0;
        slot.drift_ms = None;
        slot.mpv = Some(mpv);
        self.pool.remember(source, contents);
        self.rebase();
        if index == self.master {
            self.set_position(0.0);
            self.renew_pictures();
        }
        self.notice = None;
        Ok(())
    }

    /// Restarts instances that are gone (their window was closed) at the old position.
    /// Returns where the main output was sent, if it is one of them.
    fn ensure_loaded(&mut self) -> Result<Option<f64>> {
        let resume_at = self.position;
        let mut sent_to = None;
        let mut missing = None;
        for index in 0..self.slots.len() {
            if self.slots[index].mpv.is_some() {
                continue;
            }
            let Some(source) = self.slots[index].source.clone() else {
                continue;
            };
            let track = self.slots[index].track;
            match self.load(index, &source, track) {
                Err(error) if index == self.master => return Err(error),
                // The others play without it.
                Err(error) => {
                    missing = Some(error);
                    continue;
                }
                Ok(()) => {}
            }
            // A live stream has moved on; it resumes where it is now.
            if index == self.master && resume_at > 0.0 && !self.slots[index].is_stream() {
                if let Some(mpv) = self.slots[index].mpv.as_mut() {
                    mpv.seek(resume_at)?;
                    wait_seek(mpv)?;
                }
                self.set_position(resume_at);
                sent_to = Some(resume_at);
            }
        }
        if let Some(error) = missing {
            self.notice = Some(error.message(self.language));
        }
        Ok(sent_to)
    }

    /// The speed everything plays at. What is live comes no faster than it does.
    fn pace(&self) -> f64 {
        if self.slots[self.master].live {
            1.0
        } else {
            self.speed
        }
    }

    /// Loads the main output's video once more, now with another picture, and
    /// goes on where it was. Further picture windows get it as well.
    fn renew_main(&mut self, source: &Source) -> Result<()> {
        let master = self.master;
        if self.slots[master].source.as_ref() != Some(source) {
            // Something else was opened meanwhile.
            return Ok(());
        }
        let (was_playing, position) = (self.playing, self.position);
        let track = self.slots[master].track;
        let loaded = self.load(master, source, track);
        // After a failure the old one is still there.
        if let Some(mpv) = self.slots[master].mpv.as_mut() {
            mpv.seek(position)?;
            wait_seek(mpv)?;
        }
        self.set_position(position);
        for picture in &mut self.pictures {
            let _ = picture.mpv.seek(position);
            picture.settle_until = Instant::now() + SETTLE;
        }
        if was_playing {
            self.play_from(Some(position))?;
        }
        loaded
    }

    /// Opens `source` anew on every output that plays it, at the same place.
    fn reopen(&mut self, source: &Source) -> Result<()> {
        let master = self.master;
        let on_main = self.slots[master].source.as_ref() == Some(source);
        // It ended because it broke off: it goes on then.
        let goes_on = self.playing || (on_main && self.ended && self.queue_armed);
        let position = self.position;
        let mut outcome = Ok(());
        for index in 0..self.slots.len() {
            if self.slots[index].source.as_ref() == Some(source) {
                let track = self.slots[index].track;
                outcome = outcome.and(self.load(index, source, track));
            }
        }
        let mut sent_to = None;
        if on_main && !self.slots[master].live {
            self.seek(position)?;
            sent_to = Some(self.position);
            if let Some(mpv) = self.slots[master].mpv.as_mut() {
                wait_seek(mpv)?;
            }
        }
        if goes_on {
            self.play_from(sent_to)?;
        }
        outcome
    }

    fn play(&mut self) -> Result<()> {
        self.play_from(None)
    }

    /// Plays on. `sent_to` is where the main output was sent just before:
    /// until it is there, mpv can still name the old place, such as the start
    /// of what was only now loaded.
    fn play_from(&mut self, sent_to: Option<f64>) -> Result<()> {
        let mut begins = self.ensure_loaded()?.or(sent_to);
        // A cut entry begins at its start, also anew once it is through.
        let (start, end) = self.main_clip();
        if start.is_some() || end.is_some() {
            let from = start.unwrap_or(0.0);
            if self.position < from || end.is_some_and(|end| self.position >= end - 0.05) {
                self.seek(from)?;
                begins = Some(from);
                if let Some(mpv) = self.slots[self.master].mpv.as_mut() {
                    wait_seek(mpv)?;
                }
            }
        }
        let pace = self.pace();
        self.slots[self.master].set_pace(pace)?;
        let Some((main, mut followers)) = split_main(&mut self.slots, self.master) else {
            return Err(AppError::NothingLoaded);
        };
        let master_base = main.base;
        let master = main.mpv.as_mut().ok_or(AppError::NothingLoaded)?;
        if master.get_bool("eof-reached")?.unwrap_or(false) {
            master.seek(master_base)?;
            wait_seek(master)?;
            begins = Some(0.0);
        }
        let mut position = match begins {
            Some(from) => from,
            None => master.get_f64("time-pos")?.unwrap_or(master_base) - master_base,
        };
        // Outputs that joined a live stream later have nothing before their own
        // start. Begin where all of them have sound.
        let lead = followers
            .iter()
            .filter(|(_, slot)| slot.mpv.is_some())
            .map(|(_, slot)| slot.shift())
            .fold(0.0, f64::max);
        if position < lead {
            master.seek(master_base + lead)?;
            wait_seek(master)?;
            position = lead;
        }

        // Line the followers up first so all start from rest together. Trouble
        // with a follower must not keep the others from playing.
        let mut ready = Vec::new();
        for (index, slot) in &mut followers {
            slot.refresh_duration();
            let target = follower_target(position, slot.offset_ms);
            let covered = slot.covers(target);
            let base = slot.base;
            let Some(follower) = slot.mpv.as_mut() else {
                continue;
            };
            let prepared = set_speed(follower, &mut slot.speed, pace)
                .and_then(|()| follower.seek(base + target))
                .and_then(|()| wait_seek(follower));
            if prepared.is_ok() && covered {
                ready.push(*index);
            }
        }
        master.set("pause", false)?;
        let settle_until = Instant::now() + SETTLE;
        for (index, slot) in &mut followers {
            slot.settle_until = settle_until;
            if ready.contains(index)
                && let Some(follower) = slot.mpv.as_mut()
            {
                let _ = follower.set("pause", false);
            }
        }
        self.playing = true;
        // Else a pause right away and a jump past a cut would look like the end.
        self.ended = false;
        self.set_position(position);
        self.notice = None;
        Ok(())
    }

    fn seek(&mut self, seconds: f64) -> Result<()> {
        let Some((master_slot, followers)) = split_main(&mut self.slots, self.master) else {
            return Err(AppError::NothingLoaded);
        };
        master_slot.refresh_duration();
        let seconds = seconds.clamp(0.0, master_slot.duration.unwrap_or(0.0));
        let master_base = master_slot.base;
        let master = master_slot.mpv.as_mut().ok_or(AppError::NothingLoaded)?;
        master.seek(master_base + seconds)?;
        let settle_until = Instant::now() + SETTLE;
        for (_, slot) in followers {
            let base = slot.base;
            if let Some(follower) = slot.mpv.as_mut() {
                let _ = follower.seek(base + follower_target(seconds, slot.offset_ms));
            }
            slot.settle_until = settle_until;
        }
        for picture in &mut self.pictures {
            let _ = picture.mpv.seek(master_base + seconds);
            picture.settle_until = settle_until;
        }
        self.set_position(seconds);
        Ok(())
    }

    fn sync_step(&mut self) -> Result<()> {
        let now = Instant::now();
        let pace = self.pace();
        let (_, clip_end) = self.main_clip();
        // Another output may have become the main one, or it turned out to be live.
        self.slots[self.master].set_pace(pace)?;
        let Some((master_slot, followers)) = split_main(&mut self.slots, self.master) else {
            return Ok(());
        };
        master_slot.refresh_duration();
        let master_base = master_slot.base;
        let master_start = master_slot.start;
        let Some(master) = master_slot.mpv.as_mut() else {
            return Ok(());
        };
        let paused = master.get_bool("pause")?.unwrap_or(true);
        let ended = master.get_bool("eof-reached")?.unwrap_or(false);
        // While it waits for the network the others wait with it. They would
        // run ahead and be sent back over and over.
        let waits = master.get_bool("paused-for-cache")?.unwrap_or(false);
        // The audio clock is finer than `time-pos`, which only moves once per video frame.
        let position = match plausible(master.get_f64("audio-pts")?, master_start) {
            Some(position) => position - master_base,
            None => plausible(master.get_f64("time-pos")?, master_start)
                .map_or(self.position, |position| position - master_base),
        };
        // Cut short, it ends where the user said.
        let cut = clip_end.is_some_and(|end| position >= end);
        self.cut = cut && !paused && !ended;
        // Paused and moved past the cut by hand, it has not ended there.
        let ended = ended || self.cut || (self.ended && paused && cut);
        let playing = !paused && !ended;
        self.ended = ended;
        self.queue_armed |= playing;
        // Not through `set_position`: the outputs are borrowed here.
        self.position = position;
        self.position_at = Instant::now();
        self.playing = playing;

        let language = self.language;
        for (index, slot) in followers {
            slot.drift_ms = None;
            slot.refresh_duration();
            let target = follower_target(position, slot.offset_ms);
            let active = playing && !waits && slot.covers(target);
            let base = slot.base;
            let Some(follower) = slot.mpv.as_mut() else {
                continue;
            };
            let outcome = follow(
                follower,
                "audio-pts",
                &mut slot.speed,
                pace,
                base,
                active,
                target,
                now < slot.settle_until,
            );
            match outcome {
                Ok(outcome) => {
                    slot.drift_ms = outcome.drift.map(|seconds| seconds * 1000.0);
                    if outcome.sought {
                        slot.settle_until = Instant::now() + SETTLE;
                    }
                }
                Err(error) if !follower.is_gone(&error) => {}
                Err(_) => {
                    slot.unload();
                    let label = slot.label(index, language);
                    self.notice = Some(match language {
                        Lang::De => {
                            format!("{label} wurde beendet. „Wiedergabe“ startet sie neu.")
                        }
                        Lang::En => format!("{label} has ended. “Play” starts it again."),
                    });
                }
            }
        }
        // A picture window that fails was closed by the user: it just goes.
        self.pictures.retain_mut(|picture| {
            let outcome = follow(
                &mut picture.mpv,
                "time-pos",
                &mut picture.speed,
                pace,
                master_base,
                playing && !waits,
                position,
                now < picture.settle_until,
            );
            let outcome = match outcome {
                Ok(outcome) => outcome,
                Err(error) => return !picture.mpv.is_gone(&error),
            };
            picture.drift_ms = outcome.drift.map(|seconds| seconds * 1000.0);
            if outcome.sought {
                picture.settle_until = Instant::now() + SETTLE;
            }
            true
        });
        if self.pictures.is_empty() {
            self.next_picture = FIRST_PICTURE;
        }
        Ok(())
    }

    fn tick(&mut self) {
        for (url, why) in self.downloads.take_broken() {
            let error = crate::ytdl::failed(why);
            self.pool.fail(&Source::Stream(url), &error);
            self.notice = Some(error.message(self.language));
        }
        if self.slots[self.master].mpv.is_none() {
            // Nothing to follow; only those the user closed go.
            self.pictures
                .retain_mut(|picture| match picture.mpv.get_bool("idle-active") {
                    Err(error) => !picture.mpv.is_gone(&error),
                    Ok(_) => true,
                });
            return;
        }
        let step = self.sync_step();
        self.notice_broken_stream();
        for slot in &self.slots {
            if let (true, Some(source)) = (slot.live, &slot.source) {
                self.pool.is_live(source);
            }
        }
        if std::mem::take(&mut self.cut) {
            self.pause_all();
        }
        if let Err(error) = step {
            let master = self.master;
            if self.slots[master]
                .mpv
                .as_mut()
                .is_some_and(|mpv| !mpv.is_gone(&error))
            {
                // Only slow: the next step may find it well again.
                return;
            }
            // The master is gone, usually because its window was closed.
            for slot in &mut self.slots {
                slot.unload();
            }
            self.close_pictures();
            self.playing = false;
            self.notice = Some(
                self.language
                    .pick(
                        "Das Wiedergabefenster wurde geschlossen. „Wiedergabe“ öffnet es wieder.",
                        "The playback window was closed. “Play” opens it again.",
                    )
                    .to_string(),
            );
        }
    }

    /// A stream mpv reads itself just ends when the connection is lost. Well
    /// before its end, or without one, that is no end: the pool offers to try again.
    fn notice_broken_stream(&mut self) {
        /// Lengths of streams are not exact, in seconds.
        const EARLY: f64 = 5.0;
        let main = &mut self.slots[self.master];
        let Some(source) = main.source.clone() else {
            return;
        };
        if !self.ended || !source.is_stream() || main.fetched.is_some() {
            return;
        }
        let at_end = main
            .mpv
            .as_mut()
            .and_then(|mpv| mpv.get_bool("eof-reached").ok().flatten())
            .unwrap_or(false);
        let early = main.live || main.duration.is_some_and(|end| self.position + EARLY < end);
        if at_end && early && !self.pool.has_failed(&source) {
            let error = AppError::StreamBroke(source.name());
            log::warning("player", error.message(Lang::En));
            self.pool.fail(&source, &error);
        }
    }

    fn set_speed(&mut self, speed: f64) -> Result<()> {
        if !speed.is_finite() {
            return Ok(());
        }
        self.speed = speed.clamp(*SPEEDS.start(), *SPEEDS.end());
        let pace = self.pace();
        let settle_until = Instant::now() + SETTLE;
        let mut outcome = Ok(());
        // All at once; what is left of a gap the next steps close.
        for slot in &mut self.slots {
            outcome = outcome.and(slot.set_pace(pace));
            slot.settle_until = settle_until;
        }
        for picture in &mut self.pictures {
            let _ = set_speed(&mut picture.mpv, &mut picture.speed, pace);
            picture.settle_until = settle_until;
        }
        // The clock must not run on at the new speed from a place measured
        // before: telling all players takes a moment.
        self.tick();
        outcome
    }

    fn set_general_volume(&mut self, volume: f64) -> Result<()> {
        if !volume.is_finite() {
            return Ok(());
        }
        self.volume = volume.clamp(0.0, 100.0);
        let general = self.volume;
        let mut outcome = Ok(());
        for slot in &mut self.slots {
            let volume = slot.mpv_volume(general);
            if let Some(mpv) = slot.mpv.as_mut() {
                // One that fails must not keep the others loud.
                outcome = outcome.and(mpv.set("volume", volume));
            }
        }
        outcome
    }

    /// Tells the further windows' controls what holds now, and does what was
    /// asked for there.
    fn serve_pictures(&mut self) {
        if self.pictures.is_empty() {
            return;
        }
        let main = &self.slots[self.master];
        let state = json!({
            "playing": self.playing,
            "live": main.live,
            "position": self.position,
            "duration": main.duration.unwrap_or(0.0),
            "volume": self.volume,
            "speed": self.speed,
            "next": !self.queue.is_empty(),
            "comma": self.language == Lang::De,
        })
        .to_string();
        let mut asked = Vec::new();
        for picture in &mut self.pictures {
            // One without the script has no controls and does not mind.
            let _ = picture.mpv.command(&[
                json!("script-message"),
                json!("syncroute-state"),
                json!(state),
            ]);
            asked.extend(picture.mpv.take_script_messages());
        }
        for request in asked {
            if let Err(error) = self.do_as_asked(&request) {
                self.notice = Some(error.message(self.language));
            }
        }
    }

    /// One request of `picture.lua`; anything else is not meant for the app.
    fn do_as_asked(&mut self, request: &[String]) -> Result<()> {
        let mut words = request.iter().map(String::as_str);
        if words.next() != Some("syncroute") {
            return Ok(());
        }
        let action = words.next();
        let value = words
            .next()
            .and_then(|word| word.parse::<f64>().ok())
            .filter(|value| value.is_finite());
        match (action, value) {
            (Some("toggle"), _) if self.playing => self.pause_all(),
            (Some("toggle"), _) => self.play()?,
            (Some("next"), _) => self.skips = true,
            (Some("skip"), Some(seconds)) => self.seek(self.position + seconds)?,
            (Some("seek"), Some(seconds)) => self.seek(seconds)?,
            (Some("volume"), Some(volume)) => self.set_general_volume(volume)?,
            (Some("speed"), Some(speed)) => self.set_speed(speed)?,
            _ => {}
        }
        Ok(())
    }

    /// Closes the further picture windows; the next ones count from 2 again.
    fn close_pictures(&mut self) {
        self.pictures.clear();
        self.next_picture = FIRST_PICTURE;
    }

    /// Where a further window finds the picture of the main output.
    fn picture_location(&self) -> Result<String> {
        let main = &self.slots[self.master];
        let (Some(source), true, Some(_)) = (&main.source, main.has_video, &main.mpv) else {
            return Err(AppError::NoPicture);
        };
        // A stream would be fetched once more and need not arrive at the same moment.
        if main.is_stream() || !self.show_video {
            return Err(AppError::NoPicture);
        }
        match main.fetched.as_ref().and_then(|video| video.picture()) {
            Some(part) => self.downloads.location(part),
            None => Ok(source.location()),
        }
    }

    /// Shows what the main output plays now in the further windows that are
    /// open. Without a picture they stay, black, for the next film.
    fn renew_pictures(&mut self) {
        if self.pictures.is_empty() {
            return;
        }
        let location = self.picture_location().ok();
        self.pictures.retain_mut(|picture| {
            let Some(location) = &location else {
                picture.blank();
                return true;
            };
            let shown = load_file(&mut picture.mpv, location, LOAD_TIMEOUT)
                .and_then(|length| {
                    if length.is_none() {
                        // That was the end of the film before.
                        picture
                            .mpv
                            .wait_for_event(&["file-loaded"], PICTURE_CHANGE_TIMEOUT)?;
                    }
                    Ok(())
                })
                .and_then(|()| picture.mpv.set("pause", true))
                .and_then(|()| picture.mpv.set("speed", 1.0));
            picture.speed = 1.0;
            picture.drift_ms = None;
            picture.settle_until = Instant::now() + SETTLE;
            shown.map_or_else(|error| !picture.mpv.is_gone(&error), |()| true)
        });
    }

    /// Opens one more window with the picture of the main output's file.
    /// Like loading an output, this holds the player until the file is open.
    fn add_picture(&mut self) -> Result<()> {
        if self.pictures.len() >= MAX_PICTURES {
            return Err(AppError::TooManyPictures(MAX_PICTURES));
        }
        let location = self.picture_location()?;
        let id = self.next_picture;
        let title = self.language.pick("Bild", "Picture");
        let mut args: Vec<String> = [
            "--aid=no",
            "--vid=auto",
            "--force-window=yes",
            // mpv's own controls would move this window alone; `picture.lua` has some for all.
            "--osc=no",
            "--window-dragging=no",
            "--cursor-autohide=2500",
            // Its keys would move this window's film away from the others'.
            "--input-default-bindings=no",
        ]
        .map(String::from)
        .to_vec();
        args.push(format!("--title=Video Audio Sync Route – {title} {id}"));
        // Always: the next film in this window may be one the app fetches.
        args.extend(fetched_args());
        args.extend(self.options.extra_args.iter().cloned());
        let mut mpv = Mpv::spawn(&self.options.binary, &args)?;
        mpv.log_as(format!("picture {id}"));
        if load_file(&mut mpv, &location, LOAD_TIMEOUT)?.is_none() {
            return Err(AppError::NoPicture);
        }
        for (key, command) in [
            ("f", "cycle fullscreen"),
            ("F11", "cycle fullscreen"),
            ("MBTN_LEFT_DBL", "cycle fullscreen"),
            ("ESC", "set fullscreen no"),
        ] {
            // Without them the window still shows the film.
            let _ = mpv.command(&[json!("keybind"), json!(key), json!(command)]);
        }
        let script = PictureScript::write()
            .inspect_err(|error| log::warning("picture", format!("no controls: {error}")))
            .ok();
        if let Some(PictureScript(path)) = &script {
            // An mpv without Lua shows the film without controls.
            let _ = mpv.command(&[json!("load-script"), json!(path)]);
        }
        mpv.set("pause", true)?;
        mpv.seek(self.slots[self.master].base + self.position)?;
        self.pictures.push(Picture {
            id,
            mpv,
            _script: script,
            speed: 1.0,
            drift_ms: None,
            settle_until: Instant::now() + SETTLE,
        });
        self.next_picture += 1;
        Ok(())
    }

    /// Sets the position and notes when it was true.
    /// Where the entry the main output plays begins and ends, if it is cut.
    fn main_clip(&self) -> (Option<f64>, Option<f64>) {
        match &self.slots[self.master].source {
            Some(source) => self.pool.clip_of(source),
            None => (None, None),
        }
    }

    /// Takes what it plays off an output. Without the main output's film
    /// nothing plays, and further windows have nothing to show.
    fn clear(&mut self, slot: usize) {
        if slot == self.master {
            self.pause_all();
            // Their windows stay for the next film.
            for picture in &mut self.pictures {
                picture.blank();
            }
            self.set_position(0.0);
            // What ended is gone: the queue waits for the next title to end.
            self.ended = false;
            self.queue_armed = false;
            self.skips = false;
        }
        self.slots[slot].unload();
        self.slots[slot].source = None;
        self.slots[slot].fetched = None;
        self.slots[slot].track = None;
        self.rebase();
    }

    /// The next title, once the one that played has ended or the user skips
    /// it; the last value tells which. Entries that left the pool meanwhile
    /// are passed over.
    fn next_title(&mut self) -> Option<(u32, Source, bool)> {
        let skips = std::mem::take(&mut self.skips);
        if !(skips || self.ended && self.queue_armed) {
            return None;
        }
        while !self.queue.is_empty() {
            let item = self.queue.remove(0);
            if let Ok(source) = self.pool.queueable(item) {
                self.ended = false;
                self.queue_armed = false;
                return Some((item, source, skips));
            }
        }
        None
    }

    /// Goes on with `source`, the entry `item`, once it is `fetched`. `before`
    /// is what the main output played when its turn came. `skips`: the user did
    /// not want to wait for its end, so it may still play.
    fn follow_on(
        &mut self,
        item: u32,
        source: &Source,
        before: Option<&Source>,
        fetched: Result<()>,
        skips: bool,
    ) {
        let was_playing = self.playing;
        if (was_playing && !skips) || self.slots[self.master].source.as_ref() != before {
            // Meanwhile the user chose something else: its turn comes after that.
            self.queue.insert(0, item);
            return;
        }
        if let Err(error) = fetched.and_then(|()| self.play_next(source)) {
            log::error("player", error.message(Lang::En));
            self.pool.fail(source, &error);
            if skips {
                // The old title is still there and goes on.
                if was_playing && !self.playing {
                    let _ = self.play();
                }
                self.notice = Some(error.message(self.language));
                return;
            }
            self.notice = Some(error.message(self.language));
            // The one after it has its turn.
            self.ended = true;
            self.queue_armed = true;
        }
    }

    /// Plays `source` on the main output and on every output that played
    /// the same as it; the others keep theirs.
    fn play_next(&mut self, source: &Source) -> Result<()> {
        let old = self.slots[self.master].source.clone();
        let mut outputs = vec![self.master];
        outputs.extend((0..self.slots.len()).filter(|&index| {
            index != self.master && old.is_some() && self.slots[index].source == old
        }));
        let mut missing = None;
        for index in outputs {
            match self.load(index, source, None) {
                Err(error) if index == self.master => return Err(error),
                Err(error) => missing = Some(error),
                Ok(()) => {}
            }
        }
        self.play()?;
        // One output less is no reason for silence on the others.
        if let Some(error) = missing {
            self.notice = Some(error.message(self.language));
        }
        Ok(())
    }

    fn set_position(&mut self, position: f64) {
        self.position = position;
        self.position_at = Instant::now();
    }

    fn state(&self) -> PlayerState {
        let links = self.links.lock().unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        let slots = self
            .slots
            .iter()
            .enumerate()
            .map(|(index, slot)| SlotState {
                linked: links.count(index, now),
                ..slot.state()
            })
            .collect();
        PlayerState {
            slots,
            master: self.master,
            volume: self.volume,
            playing: self.playing,
            position: self.position,
            speed: self.pace(),
            max_height: self.downloads.max_height(),
            max_sound: self.downloads.max_sound(),
            duration: self.slots[self.master].duration.unwrap_or(0.0),
            live: self.slots[self.master].live,
            show_video: self.show_video,
            show_waveform: self.show_waveform,
            language: self.language,
            allow_listening: self.allow_listening,
            allow_picture: self.allow_picture,
            allow_control: self.allow_control,
            allow_upload: self.allow_upload,
            max_upload: self.max_upload,
            pool: self
                .pool
                .state(self.language, |url| self.downloads.arrived(url)),
            queue: self.queue.clone(),
            download: self.downloads.state(),
            pictures: self
                .pictures
                .iter()
                .map(|picture| PictureState {
                    id: picture.id,
                    drift_ms: picture.drift_ms,
                })
                .collect(),
            measured_at: self.position_at,
            notice: self.notice.clone(),
        }
    }
}

pub struct Player {
    inner: Arc<Mutex<Inner>>,
    /// The state as of the last change or sync step. Reading it never waits
    /// for a file or stream that is still loading.
    snapshot: Arc<Mutex<PlayerState>>,
    stop: Arc<AtomicBool>,
    /// The mpv executable, kept here so that asking for a waveform never
    /// waits for a source that is still loading.
    binary: Mutex<PathBuf>,
    /// The yt-dlp, here for the same reason.
    ytdl: Mutex<Option<PathBuf>>,
    waveforms: Waveforms,
    listening: Listening,
    /// The pictures of streams, fetched for browsers.
    stream_pictures: Listening,
    /// Videos of sites, fetched once for everybody. Shared with `Inner`.
    downloads: Downloads,
    /// Shared with `Inner`.
    pool: Pool,
    /// Shared with `Inner`, so that noting a browser never waits for a source that loads.
    links: Arc<Mutex<Links>>,
}

/// The outputs as the app starts with them.
fn fresh_slots() -> Vec<Slot> {
    let mut slots: Vec<Slot> = (0..MIN_SLOTS).map(|_| Slot::new()).collect();
    // A film opened right after the start is heard, in one language.
    slots[MASTER].device = AUTO_DEVICE.to_string();
    slots
}

/// The type a browser is told for a film, by the file's ending. `None` for
/// what no browser shows.
fn picture_type(path: &Path) -> Option<&'static str> {
    let ending = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ending.as_str() {
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "mov" => "video/quicktime",
        _ => return None,
    })
}

fn publish(snapshot: &Mutex<PlayerState>, state: PlayerState) {
    *snapshot.lock().unwrap_or_else(PoisonError::into_inner) = state;
}

fn lock(inner: &Mutex<Inner>) -> MutexGuard<'_, Inner> {
    // A panic elsewhere must not take the player down with it.
    inner.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Player {
    pub fn new(mut options: MpvOptions) -> Result<Self> {
        // Without one of its own, the yt-dlp that came with mpv is used.
        let binary = options.binary.clone();
        if options.ytdl.is_none() {
            options.ytdl = crate::mpv::process::locate_ytdl(&binary);
        }
        let ytdl = options.ytdl.clone();
        let slots = fresh_slots();
        let links = Arc::new(Mutex::new(Links::default()));
        let downloads = Downloads::default();
        let pool = Pool::default();
        let inner = Arc::new(Mutex::new(Inner {
            links: Arc::clone(&links),
            pictures: Vec::new(),
            next_picture: FIRST_PICTURE,
            options,
            slots,
            master: MASTER,
            volume: 100.0,
            show_video: true,
            // Working it out costs time and a pass through the whole file.
            show_waveform: false,
            language: Lang::default(),
            // Sound leaves the machine only once that was asked for.
            allow_listening: false,
            // Neither does the film.
            allow_picture: false,
            allow_control: true,
            allow_upload: false,
            max_upload: None,
            pool: pool.clone(),
            queue: Vec::new(),
            queue_armed: false,
            skips: false,
            ended: false,
            cut: false,
            downloads: downloads.clone(),
            position_at: Instant::now(),
            playing: false,
            position: 0.0,
            speed: 1.0,
            notice: None,
        }));
        let snapshot = Arc::new(Mutex::new(lock(&inner).state()));
        let stop = Arc::new(AtomicBool::new(false));
        let (ticker_inner, ticker_snapshot, ticker_stop) =
            (Arc::clone(&inner), Arc::clone(&snapshot), Arc::clone(&stop));
        thread::Builder::new()
            .name("sync".to_string())
            .spawn(move || {
                while !ticker_stop.load(Ordering::Relaxed) {
                    thread::sleep(TICK);
                    let mut inner = lock(&ticker_inner);
                    inner.tick();
                    inner.serve_pictures();
                    if let Some((item, source, skips)) = inner.next_title() {
                        let before = inner.slots[inner.master].source.clone();
                        let (downloads, ytdl) =
                            (inner.downloads.clone(), inner.options.ytdl.clone());
                        // Fetching a video takes a while; the others must not wait for it.
                        drop(inner);
                        let fetched = match &source {
                            Source::Stream(url) => downloads.obtain(url, ytdl).map(drop),
                            Source::File(_) => Ok(()),
                        };
                        inner = lock(&ticker_inner);
                        inner.follow_on(item, &source, before.as_ref(), fetched, skips);
                    }
                    publish(&ticker_snapshot, inner.state());
                }
            })
            .map_err(AppError::Spawn)?;
        Ok(Self {
            inner,
            snapshot,
            stop,
            binary: Mutex::new(binary),
            ytdl: Mutex::new(ytdl),
            waveforms: Waveforms::default(),
            listening: Listening::default(),
            stream_pictures: Listening::default(),
            downloads,
            pool,
            links,
        })
    }

    fn with<T>(&self, action: impl FnOnce(&mut Inner) -> Result<T>) -> Result<PlayerState> {
        let mut inner = lock(&self.inner);
        let outcome = action(&mut inner);
        // Also after a failure: part of the action may have taken effect.
        let state = inner.state();
        publish(&self.snapshot, state.clone());
        if let Err(error) = &outcome {
            log::error("player", error.message(Lang::En));
        }
        outcome.map(|_| state)
    }

    pub fn state(&self) -> PlayerState {
        let mut state = self
            .snapshot
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        // Goes on while a source is being loaded.
        state.pool = self
            .pool
            .state(state.language, |url| self.downloads.arrived(url));
        state
    }

    fn options(&self) -> MpvOptions {
        lock(&self.inner).options.clone()
    }

    /// Loads a file into an output and picks a starting audio track.
    pub fn load(&self, slot: usize, path: &Path) -> Result<PlayerState> {
        self.with(|inner| inner.load(slot, &Source::file(path), None))
    }

    /// Like `load`, for what a user entered: a path or a stream address.
    pub fn open(&self, slot: usize, source: &str) -> Result<PlayerState> {
        let source = Source::parse(source)?;
        // Held until it is loaded, so that it counts as in use.
        let outcome = self
            .fetch(&source)
            .and_then(|_video| self.with(|inner| inner.load(slot, &source, None)));
        match &outcome {
            Err(AppError::Cancelled | AppError::BadSlot(_)) | Ok(_) => {}
            // It stands in the pool, where it can be tried again.
            Err(error) => self.pool.fail(&source, error),
        }
        outcome
    }

    /// Tries an entry of the pool again that failed or broke off. Outputs that
    /// play it open it anew and go on where they were.
    pub fn retry(&self, item: u32) -> Result<PlayerState> {
        let source = self.pool.source(item)?;
        let path = source.text();
        let state = self.state();
        let used = |state: &PlayerState| {
            let mut slots = state.slots.iter();
            slots.any(|slot| slot.path.as_deref() == Some(&path))
        };
        if !used(&state) {
            self.pool.retry(item, &self.look())?;
            return Ok(self.state());
        }
        if !self.pool.has_failed(&source) {
            return Ok(state);
        }
        let outcome = match &source {
            Source::Stream(url) => {
                let place = || {
                    let duration = self.state().duration;
                    if duration > 0.0 {
                        self.clock().position / duration
                    } else {
                        0.0
                    }
                };
                self.downloads.obtain_at(url, self.ytdl(), &place)
            }
            Source::File(_) => Ok(None),
        }
        .and_then(|_video| self.with(|inner| inner.reopen(&source)));
        match &outcome {
            Err(AppError::Cancelled) | Ok(_) => {}
            Err(error) => {
                log::error("player", error.message(Lang::En));
                self.pool.fail(&source, error);
            }
        }
        outcome
    }

    /// Goes on with the next title of the queue now. It takes a moment; the
    /// state tells when it plays. With an empty queue nothing happens.
    pub fn next(&self) -> Result<PlayerState> {
        self.with(|inner| {
            inner.skips = !inner.queue.is_empty();
            Ok(())
        })
    }

    /// How the pool finds out what is in a source.
    fn look(&self) -> Look {
        let (binary, ytdl) = (self.binary(), self.ytdl());
        let downloads = self.downloads.clone();
        Arc::new(move |source, stopped| {
            look_into(&binary, ytdl.clone(), &downloads, source, stopped)
        })
    }

    /// Adds files and stream addresses to the pool. No output plays them yet;
    /// their tracks are found out in the background.
    pub fn add_to_pool(&self, sources: &[String]) -> Result<PlayerState> {
        let sources = sources
            .iter()
            .map(|source| Source::parse(source))
            .collect::<Result<Vec<_>>>()?;
        self.pool.add(sources, &self.look())?;
        Ok(self.state())
    }

    /// Cuts an entry of the pool: it plays from `start` to `end`, in seconds.
    pub fn set_clip(&self, item: u32, start: Option<f64>, end: Option<f64>) -> Result<PlayerState> {
        self.pool.set_clip(item, start, end)?;
        Ok(self.state())
    }

    /// Has an entry of the pool play louder or quieter by `gain` dB, at once on
    /// the outputs that play it.
    pub fn set_gain(&self, item: u32, gain: f64) -> Result<PlayerState> {
        let source = self.pool.set_gain(item, gain)?;
        self.with(|inner| {
            let (gain, general) = (inner.pool.gain_of(&source), inner.volume);
            let mut outcome = Ok(());
            for slot in &mut inner.slots {
                if slot.source.as_ref() != Some(&source) {
                    continue;
                }
                slot.gain = gain;
                let volume = slot.mpv_volume(general);
                if let Some(mpv) = slot.mpv.as_mut() {
                    outcome = outcome.and(mpv.set("volume", volume));
                }
            }
            outcome
        })
    }

    /// Sets what plays after the title of the main output, in this order:
    /// entries of the pool that have an end. The same entry may come twice.
    pub fn set_queue(&self, items: Vec<u32>) -> Result<PlayerState> {
        for &item in &items {
            self.pool.may_queue(item)?;
        }
        self.with(|inner| {
            inner.queue = items;
            Ok(())
        })
    }

    /// Further arguments for every mpv started from now on.
    pub fn set_extra_args(&self, args: Vec<String>) {
        lock(&self.inner).options.extra_args = args;
    }

    /// The videos of a playlist at a video site, at most `limit`. Empty for
    /// an address that is a single video or no site yt-dlp knows.
    pub fn playlist(&self, address: &str, limit: usize) -> Result<Vec<String>> {
        match Source::parse(address)? {
            Source::Stream(url) => self.downloads.playlist(&url, self.ytdl(), limit),
            Source::File(_) => Ok(Vec::new()),
        }
    }

    /// Takes an entry out of the pool and off every output that plays it.
    pub fn remove_from_pool(&self, item: u32) -> Result<PlayerState> {
        let source = self.pool.source(item)?;
        self.with(|inner| {
            for slot in 0..inner.slots.len() {
                if inner.slots[slot].source.as_ref() == Some(&source) {
                    inner.clear(slot);
                }
            }
            inner.pool.remove(item, |_| false)?;
            inner.queue.retain(|&queued| queued != item);
            Ok(())
        })
    }

    /// Lets an output play an entry of the pool: `track` of it, or else one
    /// that no other output plays. Another output's playback goes on.
    pub fn assign(&self, slot: usize, item: u32, track: Option<i64>) -> Result<PlayerState> {
        let (source, tracks) = self.pool.ready(item)?;
        if let Some(track) = track
            && !tracks.iter().any(|known| known.id == track)
        {
            return Err(AppError::BadTrack(track));
        }
        let state = self.state();
        let output = state.slots.get(slot).ok_or(AppError::BadSlot(slot))?;
        if output.path.as_deref() == Some(&source.text()) {
            // It is loaded there already; only the track can differ.
            return track.map_or(Ok(state), |track| self.set_track(slot, track));
        }
        let _video = self.fetch(&source)?;
        self.with(|inner| {
            let goes_on = inner.playing && slot != inner.master;
            let loaded = inner.load(slot, &source, track);
            if goes_on {
                inner.play()?;
            }
            loaded
        })
    }

    /// Where files that browsers send are kept.
    pub fn set_upload_dir(&self, dir: PathBuf) -> Result<()> {
        self.pool.set_upload_dir(dir, &self.look())
    }

    /// Takes a file a browser sends into the pool.
    pub fn upload(&self, name: &str, length: u64, content: &mut dyn Read) -> Result<PlayerState> {
        self.pool.upload(name, length, content, &self.look())?;
        Ok(self.state())
    }

    /// Allows or forbids browsers on the remote control to send files.
    pub fn set_allow_upload(&self, allow: bool) -> Result<PlayerState> {
        self.with(|inner| {
            inner.allow_upload = allow;
            Ok(())
        })
    }

    /// The largest file browsers may send, in GB; 0 for any size.
    pub fn set_max_upload(&self, gigabytes: u32) -> Result<PlayerState> {
        self.with(|inner| {
            inner.max_upload = Some(u64::from(gigabytes) * GIGABYTE).filter(|most| *most > 0);
            Ok(())
        })
    }

    /// Has the video behind an address fetched, as far as it is needed to
    /// play it. Playback goes on meanwhile: the outputs are not touched.
    fn fetch(&self, source: &Source) -> Result<Option<Arc<Download>>> {
        let Source::Stream(url) = source else {
            return Ok(None);
        };
        self.downloads
            .obtain(url, self.ytdl())
            .inspect_err(|error| log::error("download", error.message(Lang::En)))
    }

    /// Gives up opening a video that cannot be played yet.
    pub fn cancel_download(&self) {
        self.downloads.cancel();
    }

    /// Takes what it plays off an output; the pool keeps it. Without the main
    /// output's film nothing plays, and further windows have nothing to show.
    pub fn clear(&self, slot: usize) -> Result<PlayerState> {
        self.with(|inner| {
            inner.check_slot(slot)?;
            inner.clear(slot);
            Ok(())
        })
    }

    pub fn set_track(&self, slot: usize, track: i64) -> Result<PlayerState> {
        self.with(|inner| {
            inner.check_slot(slot)?;
            let slot = &mut inner.slots[slot];
            if !slot.tracks.iter().any(|t| t.id == track) {
                return Err(AppError::BadTrack(track));
            }
            if let Some(mpv) = slot.mpv.as_mut() {
                mpv.set("aid", track)?;
            }
            slot.track = Some(track);
            Ok(())
        })
    }

    pub fn set_device(&self, slot: usize, device: &str) -> Result<PlayerState> {
        self.with(|inner| {
            inner.check_slot(slot)?;
            // Two tracks on one device would only be heard mixed.
            if let Some(other) = device_user(&inner.slots, device, slot) {
                return Err(AppError::DeviceTaken(other + 1));
            }
            let slot = &mut inner.slots[slot];
            if !slot.remote_only
                && let Some(mpv) = slot.mpv.as_mut()
            {
                mpv.set("audio-device", mpv_device(device))?;
            }
            slot.device = device.to_string();
            Ok(())
        })
    }

    /// Heard in linked browsers only. The device is kept and used again once
    /// this is switched off.
    pub fn set_remote_only(&self, slot: usize, remote_only: bool) -> Result<PlayerState> {
        self.with(|inner| {
            inner.check_slot(slot)?;
            // Its device was free for the others meanwhile.
            if !remote_only && device_user(&inner.slots, &inner.slots[slot].device, slot).is_some()
            {
                inner.slots[slot].device = NO_DEVICE.to_string();
            }
            let slot = &mut inner.slots[slot];
            let before = std::mem::replace(&mut slot.remote_only, remote_only);
            let device = slot.mpv_device().to_string();
            if let Some(mpv) = slot.mpv.as_mut()
                && let Err(error) = mpv.set("audio-device", device)
            {
                slot.remote_only = before;
                return Err(error);
            }
            Ok(())
        })
    }

    /// Notes that a browser is linked to an output, as long as that is allowed.
    pub fn link(&self, slot: usize, browser: &str) {
        if self.state().allow_listening {
            self.links
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .seen(browser, slot, Instant::now());
        }
    }

    /// `volume` is 0..=100.
    pub fn set_volume(&self, slot: usize, volume: f64) -> Result<PlayerState> {
        self.with(|inner| {
            inner.check_slot(slot)?;
            let general = inner.volume;
            let slot = &mut inner.slots[slot];
            let volume = if volume.is_finite() {
                volume.clamp(0.0, 100.0)
            } else {
                100.0
            };
            let before = std::mem::replace(&mut slot.volume, volume);
            let wanted = slot.mpv_volume(general);
            if let Some(mpv) = slot.mpv.as_mut()
                && let Err(error) = mpv.set("volume", wanted)
            {
                slot.volume = before;
                return Err(error);
            }
            Ok(())
        })
    }

    /// The general volume, 0..=100: turns all outputs up or down together and
    /// leaves their volumes among each other as they are.
    pub fn set_general_volume(&self, volume: f64) -> Result<PlayerState> {
        self.with(|inner| inner.set_general_volume(volume))
    }

    /// How fast everything plays, 1 being normal. The pitch stays. A live
    /// stream always plays at its own speed.
    pub fn set_speed(&self, speed: f64) -> Result<PlayerState> {
        self.with(|inner| inner.set_speed(speed))
    }

    /// The most kbit/s the sound of videos may have that are fetched from now
    /// on; `None` for the best there is.
    pub fn set_max_sound(&self, rate: Option<u32>) -> Result<PlayerState> {
        self.downloads
            .set_max_sound(rate.map(|rate| rate.clamp(*SOUND_RATES.start(), *SOUND_RATES.end())));
        self.with(|_| Ok(()))
    }

    /// The most lines the picture of a fetched video may have; `None` for the
    /// best there is. If the main output plays such a video, the other picture
    /// is fetched while playback goes on, and then takes its place.
    pub fn set_max_height(&self, height: Option<u32>) -> Result<PlayerState> {
        let height = height.map(|lines| lines.clamp(*HEIGHTS.start(), *HEIGHTS.end()));
        let before = self.downloads.set_max_height(height);
        self.with(|_| Ok(()))?;
        let outcome = self.renew_picture(height);
        if outcome.is_err() && self.downloads.max_height() == height {
            // The picture stayed as it was, so does the choice.
            self.downloads.set_max_height(before);
            self.with(|_| Ok(()))?;
        }
        outcome
    }

    fn renew_picture(&self, height: Option<u32>) -> Result<PlayerState> {
        let state = self.state();
        let main = &state.slots[state.master];
        let (Some(video), Some(address)) = (&main.video, &main.path) else {
            return Ok(state);
        };
        if video.fits(height) {
            return Ok(state);
        }
        let place = || {
            let duration = self.state().duration;
            if duration > 0.0 {
                self.clock().position / duration
            } else {
                0.0
            }
        };
        let wanted = self
            .downloads
            .obtain_at(address, self.ytdl(), &place)
            .inspect_err(|error| log::error("download", error.message(Lang::En)))?;
        // Another choice was made meanwhile, or the site has nothing else now.
        if self.downloads.max_height() != height
            || wanted.is_none_or(|wanted| wanted.height == video.height)
        {
            return Ok(self.state());
        }
        let source = Source::parse(address)?;
        self.with(|inner| inner.renew_main(&source))
    }

    /// Jumps ahead by `seconds`, or back if negative.
    pub fn skip(&self, seconds: f64) -> Result<PlayerState> {
        self.with(|inner| {
            if seconds.is_finite() {
                inner.seek(inner.position + seconds)?;
            }
            Ok(())
        })
    }

    pub fn set_muted(&self, slot: usize, muted: bool) -> Result<PlayerState> {
        self.with(|inner| {
            inner.check_slot(slot)?;
            let slot = &mut inner.slots[slot];
            if let Some(mpv) = slot.mpv.as_mut() {
                mpv.set("mute", muted)?;
            }
            slot.muted = muted;
            Ok(())
        })
    }

    /// Delay of an output relative to the main one in ms; negative plays
    /// earlier. Takes effect on the next sync step. The main output sets the
    /// clock and has no offset.
    pub fn set_offset(&self, slot: usize, offset_ms: f64) -> Result<PlayerState> {
        self.with(|inner| {
            inner.check_slot(slot)?;
            if slot == inner.master {
                return Err(AppError::MasterOffset);
            }
            if offset_ms.is_finite() {
                inner.slots[slot].offset_ms = offset_ms.clamp(-MAX_OFFSET_MS, MAX_OFFSET_MS);
            }
            Ok(())
        })
    }

    /// Adds an output. With `copy` and a file in the main output, the new one
    /// plays the same file on a track no other output uses yet.
    pub fn add_slot(&self, copy: bool) -> Result<PlayerState> {
        self.with(|inner| {
            if inner.slots.len() >= MAX_SLOTS {
                return Err(AppError::TooManySlots(MAX_SLOTS));
            }
            let was_playing = inner.playing;
            inner.slots.push(Slot::new());
            if copy && let Some(path) = inner.slots[inner.master].source.clone() {
                let index = inner.slots.len() - 1;
                // The output exists even if its file fails to load.
                if let Err(error) = inner.load(index, &path, None) {
                    inner.notice = Some(error.message(inner.language));
                }
                if was_playing {
                    inner.play()?;
                }
            }
            Ok(())
        })
    }

    /// Removes an output; later outputs move up. The main output cannot be
    /// removed, so there is always one.
    pub fn remove_slot(&self, slot: usize) -> Result<PlayerState> {
        self.with(|inner| {
            inner.check_slot(slot)?;
            if slot == inner.master {
                return Err(AppError::SlotRequired);
            }
            inner.slots.remove(slot);
            if slot < inner.master {
                inner.master -= 1;
            }
            Ok(())
        })
    }

    /// Puts an output at another place in the list; those in between move
    /// over. The main output stays the main one wherever it ends up.
    pub fn move_slot(&self, from: usize, to: usize) -> Result<PlayerState> {
        self.with(|inner| {
            inner.check_slot(from)?;
            inner.check_slot(to)?;
            let slot = inner.slots.remove(from);
            inner.slots.insert(to, slot);
            inner.master = master_after_move(inner.master, from, to);
            Ok(())
        })
    }

    /// Makes another output the main one: it sets the clock from now on and
    /// shows the picture. What is heard stays as it was lined up, so the
    /// starts are counted from the new main output. Both outputs start their
    /// players anew, because only the main one has a picture.
    pub fn set_master(&self, slot: usize) -> Result<PlayerState> {
        self.with(|inner| {
            inner.check_slot(slot)?;
            let old = inner.master;
            if slot == old {
                return Ok(());
            }
            let was_playing = inner.playing;
            inner.pause_all();
            let shift = inner.slots[slot].offset_ms;
            for other in &mut inner.slots {
                other.offset_ms = (other.offset_ms - shift).clamp(-MAX_OFFSET_MS, MAX_OFFSET_MS);
            }
            inner.slots[slot].offset_ms = 0.0;
            // The same moment, on the new main output's timeline.
            let position = follower_target(inner.position, shift).max(0.0);
            inner.master = slot;
            for index in [old, slot] {
                inner.slots[index].mpv = None;
            }
            inner.set_position(position);
            inner.ensure_loaded()?;
            inner.rebase();
            if inner.slots[slot].mpv.is_some() {
                inner.seek(position)?;
                if was_playing {
                    inner.play()?;
                }
            } else {
                inner.set_position(0.0);
            }
            Ok(())
        })
    }

    /// Names an output. An empty name gives it back its number.
    pub fn set_name(&self, slot: usize, name: &str) -> Result<PlayerState> {
        self.with(|inner| {
            inner.check_slot(slot)?;
            inner.slots[slot].name = clean_name(name);
            Ok(())
        })
    }

    /// The outputs as they are set up right now, to be saved.
    pub fn setup(&self) -> Setup {
        let inner = lock(&self.inner);
        let (pool, pool_gains): (Vec<_>, Vec<_>) = inner
            .pool
            .state(inner.language, |_| None)
            .into_iter()
            .map(|item| (item.path, item.gain))
            .unzip();
        Setup {
            master: inner.master,
            outputs: inner
                .slots
                .iter()
                .map(|slot| OutputSetup {
                    name: slot.name.clone(),
                    device: slot.device.clone(),
                    volume: slot.volume,
                    muted: slot.muted,
                    remote_only: slot.remote_only,
                    offset_ms: slot.offset_ms,
                    source: slot.source.as_ref().map(Source::text),
                    track: slot.track,
                })
                .collect(),
            pool,
            pool_gains,
            ..Setup::default()
        }
    }

    /// The setup and what belongs to this session alone: volume of all
    /// outputs, speed and position.
    pub fn last_setup(&self) -> Setup {
        let state = self.state();
        let (speed, waiting) = {
            let inner = lock(&self.inner);
            let main = &inner.slots[inner.master];
            // Its player has ended, say with its window; Play goes on from there.
            (inner.speed, main.source.is_some() && main.mpv.is_none())
        };
        Setup {
            volume: Some(state.volume),
            // What the user chose; a live stream plays at its own meanwhile.
            speed: Some(speed),
            // A live stream is somewhere else next time.
            position: (!state.live && (state.duration > 0.0 || waiting)).then_some(state.position),
            ..self.setup()
        }
    }

    /// Replaces the outputs by a saved setup and loads its sources, the main
    /// output's first. A source that fails leaves its output empty and is
    /// named in the notice; everything else is still restored.
    pub fn apply_setup(&self, setup: &Setup) -> Result<PlayerState> {
        // First, and without holding up what plays now.
        let mut videos = Vec::new();
        let mut refused: HashMap<&str, AppError> = HashMap::new();
        for text in setup.outputs.iter().filter_map(|o| o.source.as_deref()) {
            if refused.contains_key(text) {
                continue;
            }
            // What is no source at all is reported below.
            let Ok(source) = Source::parse(text) else {
                continue;
            };
            match self.fetch(&source) {
                Ok(video) => videos.push(video),
                Err(AppError::Cancelled) => return Err(AppError::Cancelled),
                Err(error) => drop(refused.insert(text, error)),
            }
        }
        self.with(|inner| {
            inner.pause_all();
            inner.pool.clear();
            let gains = setup.pool.iter().cloned();
            inner
                .pool
                .set_gains(gains.zip(setup.pool_gains.iter().copied()));
            inner.queue.clear();
            let count = setup.outputs.len().clamp(MIN_SLOTS, MAX_SLOTS);
            let master = if setup.master < count {
                setup.master
            } else {
                MASTER
            };
            inner.close_pictures();
            // The old outputs end here, their players with them.
            inner.slots = (0..count)
                .map(|index| {
                    let mut slot = Slot::new();
                    let Some(saved) = setup.outputs.get(index) else {
                        return slot;
                    };
                    slot.name = saved.name.as_deref().and_then(clean_name);
                    slot.device = if saved.device.trim().is_empty() {
                        AUTO_DEVICE.to_string()
                    } else {
                        saved.device.clone()
                    };
                    if saved.volume.is_finite() {
                        slot.volume = saved.volume.clamp(0.0, 100.0);
                    }
                    slot.muted = saved.muted;
                    slot.remote_only = saved.remote_only;
                    if saved.offset_ms.is_finite() && index != master {
                        slot.offset_ms = saved.offset_ms.clamp(-MAX_OFFSET_MS, MAX_OFFSET_MS);
                    }
                    slot
                })
                .collect();
            // A setup from before each device belonged to one output.
            for index in 1..inner.slots.len() {
                let device = inner.slots[index].device.clone();
                let earlier = device_user(&inner.slots[..index], &device, index);
                if !inner.slots[index].remote_only && earlier.is_some() {
                    inner.slots[index].device = NO_DEVICE.to_string();
                }
            }
            inner.master = master;
            inner.set_position(0.0);
            if let Some(volume) = setup.volume.filter(|volume| volume.is_finite()) {
                inner.volume = volume.clamp(0.0, 100.0);
            }
            if let Some(speed) = setup.speed.filter(|speed| speed.is_finite()) {
                inner.speed = speed.clamp(*SPEEDS.start(), *SPEEDS.end());
            }

            let mut failed = Vec::new();
            let order = std::iter::once(master).chain((0..count).filter(|index| *index != master));
            for index in order {
                let Some(saved) = setup.outputs.get(index) else {
                    continue;
                };
                let Some(text) = saved.source.as_deref() else {
                    continue;
                };
                if let Some(error) = refused.get(text) {
                    failed.push(error.message(inner.language));
                    continue;
                }
                let loaded =
                    Source::parse(text).and_then(|source| inner.load(index, &source, saved.track));
                if let Err(error) = loaded {
                    failed.push(error.message(inner.language));
                }
            }
            if let Some(position) = setup.position.filter(|at| at.is_finite() && *at > 0.0)
                && inner.slots[master].mpv.is_some()
                && !inner.slots[master].live
                && let Err(error) = inner.seek(position)
            {
                failed.push(error.message(inner.language));
            }
            inner.notice = failed.first().map(|error| {
                let lead = inner.language.pick(
                    "Nicht alles ließ sich laden.",
                    "Not everything could be loaded.",
                );
                format!("{lead} {error}")
            });
            Ok(())
        })?;
        // What no output plays. The others are there already.
        let rest = setup
            .pool
            .iter()
            .filter_map(|text| Source::parse(text).ok())
            .collect();
        self.pool.add(rest, &self.look())?;
        Ok(self.state())
    }

    /// Opens one more window with the film's picture, for a further
    /// projector or screen. It follows the main output without sound.
    pub fn add_picture(&self) -> Result<PlayerState> {
        self.with(Inner::add_picture)
    }

    /// Closes the further picture window with this number.
    pub fn remove_picture(&self, id: u32) -> Result<PlayerState> {
        self.with(|inner| {
            let before = inner.pictures.len();
            inner.pictures.retain(|picture| picture.id != id);
            if inner.pictures.len() == before {
                return Err(AppError::BadPicture);
            }
            if inner.pictures.is_empty() {
                inner.next_picture = FIRST_PICTURE;
            }
            Ok(())
        })
    }

    /// The yt-dlp mpv is to use for pages of video sites, from the next
    /// source loaded on. `None` leaves mpv to look on the PATH.
    pub fn set_ytdl(&self, ytdl: Option<PathBuf>) {
        // Another version may lie in the same place now.
        crate::ytdl::forget_known();
        lock(&self.inner).options.ytdl = ytdl.clone();
        *self.ytdl.lock().unwrap_or_else(PoisonError::into_inner) = ytdl;
    }

    fn ytdl(&self) -> Option<PathBuf> {
        self.ytdl
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Another mpv executable, for everything loaded from now on.
    pub fn set_binary(&self, binary: PathBuf) {
        lock(&self.inner).options.binary = binary.clone();
        *self.binary.lock().unwrap_or_else(PoisonError::into_inner) = binary;
    }

    /// The mpv executable in use.
    pub fn binary(&self) -> PathBuf {
        self.binary
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Back to how the app starts: nothing loaded, one output with its
    /// first settings, full general volume. The app's settings stay.
    pub fn reset(&self) -> Result<PlayerState> {
        self.with(|inner| {
            inner.pause_all();
            // The old outputs end here, their players with them.
            inner.close_pictures();
            inner.slots = fresh_slots();
            inner.pool.clear();
            inner.queue.clear();
            inner.master = MASTER;
            inner.volume = 100.0;
            inner.speed = 1.0;
            inner.set_position(0.0);
            inner.notice = None;
            Ok(())
        })
    }

    /// The main output's film as a file a browser can show, with its type.
    /// Only while that is allowed and the picture is switched on. For a stream
    /// once `browser_picture` says it is ready.
    pub fn picture_file(&self) -> Option<(Content, &'static str)> {
        let state = self.state();
        let main = state.slots.get(state.master)?;
        if !state.allow_picture || !state.show_video || !main.has_video {
            return None;
        }
        if main.fetched {
            // The one that plays, even while another quality is on its way.
            let video = main.video.as_ref()?;
            let part = video.picture()?;
            let kind = fetched_type(&mut growing::open(part.path()).ok()?)?;
            return Some((part.content()?, kind));
        }
        if main.is_stream {
            let address = main.finite_stream()?;
            return match self.stream_pictures.get_picture(self.ytdl(), address) {
                ListenState::Ready { file } => self.stream_pictures.open_picture(&file),
                _ => None,
            };
        }
        let path = Path::new(main.path.as_deref()?);
        let kind = picture_type(path)?;
        Some((Content::whole(File::open(path).ok()?).ok()?, kind))
    }

    /// Whether `picture_file` has something for a browser. Asking for a
    /// stream's picture starts fetching it; for that somebody has to keep asking.
    pub fn browser_picture(&self) -> BrowserPicture {
        let state = self.state();
        let stream = state
            .slots
            .get(state.master)
            .filter(|main| state.allow_picture && state.show_video && main.has_video)
            .and_then(SlotState::finite_stream);
        if let Some(address) = stream {
            return match self.stream_pictures.get_picture(self.ytdl(), address) {
                ListenState::None => BrowserPicture::None,
                ListenState::Pending => BrowserPicture::Pending,
                ListenState::Ready { .. } => BrowserPicture::Ready,
            };
        }
        if self.picture_file().is_some() {
            BrowserPicture::Ready
        } else {
            BrowserPicture::None
        }
    }

    /// What every output and its mpv report right now, one line per output.
    /// For test failures and bug reports.
    pub fn diagnostics(&self) -> Vec<String> {
        const PROPERTIES: [&str; 10] = [
            "pause",
            "speed",
            "audio-pts",
            "time-pos",
            "paused-for-cache",
            "eof-reached",
            "seeking",
            "demuxer-start-time",
            "duration",
            "mpv-version",
        ];
        let mut inner = lock(&self.inner);
        inner
            .slots
            .iter_mut()
            .enumerate()
            .map(|(index, slot)| {
                let own = format!(
                    "output {}: start={} base={} speed={} live={} offset={} drift={:?}",
                    index + 1,
                    slot.start,
                    slot.base,
                    slot.speed,
                    slot.live,
                    slot.offset_ms,
                    slot.drift_ms
                );
                let Some(mpv) = slot.mpv.as_mut() else {
                    return format!("{own} | no mpv");
                };
                let reported: Vec<String> = PROPERTIES
                    .iter()
                    .map(|property| match mpv.get(property) {
                        Ok(Some(value)) => format!("{property}={value}"),
                        Ok(None) => format!("{property}=-"),
                        Err(error) => format!("{property}: {error}"),
                    })
                    .collect();
                format!("{own} | {}", reported.join(" "))
            })
            .collect()
    }

    /// Sets the app window the main output draws into. Takes effect the next
    /// time that output loads something.
    pub fn set_video_window(&self, window: Option<u64>) {
        lock(&self.inner).options.video_window = window;
    }

    /// The language messages are written in.
    pub fn language(&self) -> Lang {
        self.state().language
    }

    /// Sets the language of the interface and of the messages from now on.
    pub fn set_language(&self, language: Lang) -> Result<PlayerState> {
        self.with(|inner| {
            inner.language = language;
            Ok(())
        })
    }

    /// Switches the waveforms in the clips on or off. Off, none is worked out.
    pub fn set_show_waveform(&self, show: bool) -> Result<PlayerState> {
        self.with(|inner| {
            inner.show_waveform = show;
            Ok(())
        })
    }

    pub fn set_show_video(&self, show: bool) -> Result<PlayerState> {
        self.with(|inner| {
            inner.show_video = show;
            if !show {
                inner.close_pictures();
            }
            let master = inner.master;
            if let Some(mpv) = inner.slots[master].mpv.as_mut() {
                mpv.set("vid", if show { "auto" } else { "no" })?;
            }
            Ok(())
        })
    }

    pub fn play(&self) -> Result<PlayerState> {
        self.with(Inner::play)
    }

    pub fn pause(&self) -> Result<PlayerState> {
        self.with(|inner| {
            inner.pause_all();
            Ok(())
        })
    }

    pub fn stop(&self) -> Result<PlayerState> {
        self.with(|inner| {
            inner.pause_all();
            if inner.slots[inner.master].mpv.is_some() {
                inner.seek(0.0)?;
            }
            inner.set_position(0.0);
            Ok(())
        })
    }

    pub fn seek(&self, seconds: f64) -> Result<PlayerState> {
        self.with(|inner| inner.seek(seconds))
    }

    /// The system's audio outputs as mpv sees them.
    pub fn devices(&self) -> Result<Vec<OutputDevice>> {
        let options = self.options();
        let mut mpv = Mpv::spawn(&options.binary, &options.extra_args)?;
        let list = mpv.get("audio-device-list")?.unwrap_or(Value::Null);
        Ok(parse_devices(&list))
    }

    /// Plays a short melody on `device`; `melody` picks one of eight, so each
    /// output can have its own. Fails if the device cannot be opened.
    pub fn test_device(&self, device: &str, melody: usize) -> Result<()> {
        // mpv would play into the void and call it a success.
        if device == NO_DEVICE {
            return Err(AppError::DeviceUnavailable(device.to_string()));
        }
        let options = self.options();
        let mut args = vec![
            format!("--audio-device={device}"),
            "--vid=no".to_string(),
            "--pause=no".to_string(),
            "--keep-open=no".to_string(),
            "--audio-fallback-to-null=no".to_string(),
        ];
        args.extend(options.extra_args);
        let mut mpv = Mpv::spawn(&options.binary, &args)?;
        if load_file(&mut mpv, &test_melody(melody), LOAD_TIMEOUT)?.is_none() {
            return Err(AppError::DeviceUnavailable(device.to_string()));
        }
        // The device is opened when playback starts, right after loading. With
        // `--keep-open=no` mpv goes idle once the tone is through.
        let deadline = Instant::now() + Duration::from_secs(4);
        let mut opened = false;
        while Instant::now() < deadline {
            opened = opened || mpv.get("current-ao")?.is_some_and(|ao| ao.is_string());
            if mpv.get_bool("idle-active")?.unwrap_or(false) {
                break;
            }
            thread::sleep(POLL);
        }
        if opened {
            Ok(())
        } else {
            Err(AppError::DeviceUnavailable(device.to_string()))
        }
    }

    /// Ends the sync thread and closes both mpv instances.
    /// Where waveforms are kept between sessions.
    pub fn set_cache_dir(&self, dir: PathBuf) {
        self.waveforms.set_cache_dir(dir);
    }

    /// Whether `url` was turned away as copy-protected.
    pub fn is_protected(&self, url: &str) -> bool {
        self.downloads.is_protected(url)
    }

    /// Where the pictures of streams are written for browsers; emptied now.
    pub fn set_picture_dir(&self, dir: PathBuf) {
        self.stream_pictures.set_dir(dir);
    }

    /// How many fetched videos are kept that nothing uses any more.
    pub fn set_kept_videos(&self, count: usize) {
        self.downloads.set_kept(count);
    }

    /// Where videos of sites are kept, also for the next session.
    pub fn set_download_dir(&self, dir: PathBuf) {
        self.downloads.set_dir(dir);
    }

    /// Where the sound for listening browsers is written; emptied now.
    pub fn set_listen_dir(&self, dir: PathBuf) {
        self.listening.set_dir(dir);
    }

    /// Allows or forbids browsers on the remote control to show the film's picture.
    pub fn set_allow_picture(&self, allow: bool) -> Result<PlayerState> {
        self.with(|inner| {
            inner.allow_picture = allow;
            Ok(())
        })
    }

    /// Allows or forbids browsers on the remote control to steer playback.
    pub fn set_allow_control(&self, allow: bool) -> Result<PlayerState> {
        self.with(|inner| {
            inner.allow_control = allow;
            Ok(())
        })
    }

    /// Allows or forbids browsers on the remote control to play the sound themselves.
    pub fn set_allow_listening(&self, allow: bool) -> Result<PlayerState> {
        self.with(|inner| {
            inner.allow_listening = allow;
            Ok(())
        })
    }

    /// The playback position at this very moment, for browsers that play
    /// along. The state only holds the position of the last sync step.
    pub fn clock(&self) -> Clock {
        let state = self.state();
        let since = if state.playing {
            // Without a fresh measurement the clock must not run away.
            state
                .measured_at
                .elapsed()
                .as_secs_f64()
                .min(MAX_CLOCK_AHEAD)
        } else {
            0.0
        };
        Clock {
            playing: state.playing,
            position: state.position + since * state.speed,
            speed: state.speed,
        }
    }

    /// The sound of what an output plays, as a file for a browser. Written
    /// in the background: `Pending` until it is there. Not for live streams,
    /// and only while listening is allowed.
    pub fn listen(&self, slot: usize) -> Result<ListenState> {
        let state = self.state();
        let output = state.slots.get(slot).ok_or(AppError::BadSlot(slot))?;
        if !state.allow_listening {
            return Ok(ListenState::None);
        }
        let (Some(path), Some(track)) = (&output.path, output.track) else {
            return Ok(ListenState::None);
        };
        let seconds = output.duration.unwrap_or(0.0);
        if output.fetched {
            let Some(video) = self.downloads.known(path) else {
                return Ok(ListenState::None);
            };
            let Some((part, inner)) = video.sound(track) else {
                return Ok(ListenState::None);
            };
            return Ok(self.listening.get_download(
                &self.binary(),
                self.downloads.location(part)?,
                inner,
                &part.key(),
                seconds,
            ));
        }
        if output.is_stream {
            return Ok(output.finite_stream().map_or(ListenState::None, |address| {
                self.listening
                    .get_stream(&self.binary(), self.ytdl(), address, track, seconds)
            }));
        }
        Ok(self
            .listening
            .get(&self.binary(), Path::new(path), track, seconds))
    }

    /// Opens a file `listen` named. `None` if there is none or listening is not allowed.
    pub fn listen_file(&self, name: &str) -> Option<Content> {
        if !self.state().allow_listening {
            return None;
        }
        self.listening.open(name)
    }

    /// The waveform of what an output plays, for its clip on the timeline.
    /// Worked out in the background: `Pending` until it is there. Streams
    /// have none, and neither has anything while waveforms are switched off.
    pub fn waveform(&self, slot: usize) -> Result<WaveformState> {
        let state = self.state();
        let output = state.slots.get(slot).ok_or(AppError::BadSlot(slot))?;
        if !state.show_waveform {
            return Ok(WaveformState::None);
        }
        let (Some(path), Some(track)) = (&output.path, output.track) else {
            return Ok(WaveformState::None);
        };
        if output.fetched {
            return Ok(self.fetched_waveform(path, track));
        }
        if output.is_stream {
            return Ok(WaveformState::None);
        }
        Ok(self.waveforms.get(&self.binary(), Path::new(path), track))
    }

    /// The waveform of an entry of the pool, for cutting it: that of its first
    /// audio track. As `waveform`, but whatever the setting for the clips is.
    pub fn pool_waveform(&self, item: u32) -> Result<WaveformState> {
        let (source, tracks) = self.pool.ready(item)?;
        let Some(track) = tracks.first().map(|track| track.id) else {
            return Ok(WaveformState::None);
        };
        Ok(match &source {
            Source::File(path) => self.waveforms.get(&self.binary(), path, track),
            Source::Stream(url) => self.fetched_waveform(url, track),
        })
    }

    fn fetched_waveform(&self, url: &str, track: i64) -> WaveformState {
        let video = self.downloads.known(url);
        match video.as_ref().and_then(|video| video.sound(track)) {
            Some((part, inner)) if part.is_whole() => {
                self.waveforms.get(&self.binary(), part.path(), inner)
            }
            Some(_) => WaveformState::Pending,
            None => WaveformState::None,
        }
    }

    pub fn shutdown(&self) {
        self.stop.store(true, Ordering::Relaxed);
        self.waveforms.stop();
        self.listening.stop();
        self.downloads.stop();
        self.pool.stop();
        self.stream_pictures.stop();
        let mut inner = lock(&self.inner);
        // Their windows would outlive the app.
        inner.close_pictures();
        for slot in &mut inner.slots {
            slot.unload();
        }
        inner.playing = false;
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_before_the_start_of_a_stream_is_not_believed() {
        assert_eq!(plausible(Some(0.0), 1.4), None);
        assert_eq!(plausible(Some(1.38), 1.4), Some(1.38));
        assert_eq!(plausible(Some(0.0), 0.0), Some(0.0));
        assert_eq!(plausible(None, 0.0), None);
    }

    #[test]
    fn a_better_guess_of_the_length_does_not_make_a_stream_live() {
        let mut slot = Slot::new();
        let start = Instant::now();
        slot.note_duration(1.0, start);
        slot.note_duration(4.0, start + Duration::from_millis(300));
        slot.note_duration(4.0, start + Duration::from_secs(9));
        assert_eq!((slot.live, slot.duration), (false, Some(4.0)));
        slot.note_duration(6.0, start + Duration::from_secs(10));
        assert_eq!((slot.live, slot.duration), (true, Some(6.0)));
    }

    #[test]
    fn only_streams_with_an_end_are_fetched_for_browsers() {
        let mut slot = Slot::new();
        slot.source = Some(Source::Stream("https://x/playlist".to_string()));
        slot.address = Some("https://x/first".to_string());
        assert_eq!(slot.state().finite_stream(), None, "length not known");
        slot.duration = Some(60.0);
        // The first video itself, not the playlist it came from.
        assert_eq!(slot.state().finite_stream(), Some("https://x/first"));
        slot.live = true;
        assert_eq!(slot.state().finite_stream(), None, "live");
        slot.live = false;
        slot.source = Some(Source::File("/a.mkv".into()));
        assert_eq!(slot.state().finite_stream(), None, "a file");
    }

    #[test]
    fn browsers_are_told_the_type_of_films_they_may_know() {
        assert_eq!(
            picture_type(Path::new("/a/Film.MKV")),
            Some("video/x-matroska")
        );
        assert_eq!(picture_type(Path::new("/a/film.mp4")), Some("video/mp4"));
        assert_eq!(picture_type(Path::new("/a/film.m4v")), Some("video/mp4"));
        assert_eq!(picture_type(Path::new("/a/film.webm")), Some("video/webm"));
        assert_eq!(
            picture_type(Path::new("/a/film.mov")),
            Some("video/quicktime")
        );
        assert_eq!(picture_type(Path::new("/a/film.avi")), None);
        assert_eq!(picture_type(Path::new("/a/film")), None);
    }

    #[test]
    fn the_general_volume_scales_an_outputs_own() {
        let mut slot = Slot::new();
        assert_eq!(slot.mpv_volume(100.0), DEFAULT_VOLUME);
        slot.volume = 80.0;
        assert_eq!(slot.mpv_volume(50.0), 40.0);
        assert_eq!(slot.mpv_volume(0.0), 0.0);
        // Twice the third root of two is twice as loud once mpv took the power.
        slot.gain = 20.0 * 2_f64.log10();
        assert!(((slot.mpv_volume(100.0) / 80.0).powi(3) - 2.0).abs() < 1e-9);
    }

    #[test]
    fn the_main_output_keeps_its_role_when_outputs_move() {
        // It moves itself.
        assert_eq!(master_after_move(0, 0, 3), 3);
        assert_eq!(master_after_move(2, 2, 0), 0);
        // Another one passes it, in either direction.
        assert_eq!(master_after_move(2, 0, 2), 1);
        assert_eq!(master_after_move(2, 0, 3), 1);
        assert_eq!(master_after_move(1, 3, 1), 2);
        assert_eq!(master_after_move(1, 3, 0), 2);
        // Moves on one side of it leave it alone.
        assert_eq!(master_after_move(2, 0, 1), 2);
        assert_eq!(master_after_move(0, 1, 3), 0);
        assert_eq!(master_after_move(1, 1, 1), 1);
    }

    #[test]
    fn the_others_keep_their_places_around_the_main_output() {
        let mut slots: Vec<Slot> = (0..4).map(|_| Slot::new()).collect();
        for (index, slot) in slots.iter_mut().enumerate() {
            slot.volume = index as f64;
        }
        let (main, followers) = split_main(&mut slots, 2).unwrap();
        assert_eq!(main.volume, 2.0);
        let places: Vec<(usize, f64)> = followers
            .iter()
            .map(|(index, slot)| (*index, slot.volume))
            .collect();
        assert_eq!(places, [(0, 0.0), (1, 1.0), (3, 3.0)]);
        assert!(split_main(&mut slots, 4).is_none());
    }

    #[test]
    fn outputs_are_named_and_get_their_number_back() {
        let options = MpvOptions {
            binary: "mpv-is-not-needed-here".into(),
            ..MpvOptions::default()
        };
        let player = Player::new(options).unwrap();
        player.add_slot(false).unwrap();
        let state = player.set_name(1, "  Kopfhörer \t links ").unwrap();
        assert_eq!(state.slots[1].name.as_deref(), Some("Kopfhörer links"));
        let long = "ä".repeat(MAX_NAME_CHARS + 5);
        let state = player.set_name(0, &long).unwrap();
        assert_eq!(
            state.slots[0]
                .name
                .as_ref()
                .map(|name| name.chars().count()),
            Some(MAX_NAME_CHARS)
        );
        assert!(player.set_name(1, "   ").unwrap().slots[1].name.is_none());
        assert!(matches!(player.set_name(9, "x"), Err(AppError::BadSlot(9))));
    }

    #[test]
    fn the_language_is_part_of_the_state_and_names_the_outputs() {
        let options = MpvOptions {
            binary: "mpv-is-not-needed-here".into(),
            ..MpvOptions::default()
        };
        let player = Player::new(options).unwrap();
        assert_eq!(player.language(), Lang::De);
        assert_eq!(player.set_language(Lang::En).unwrap().language, Lang::En);
        assert_eq!(player.language(), Lang::En);

        let mut slot = Slot::new();
        assert_eq!(slot.label(1, Lang::De), "Ausgabe 2");
        assert_eq!(slot.label(1, Lang::En), "Output 2");
        // A name the user gave is the same in every language.
        slot.name = Some("Kopfhörer".to_string());
        assert_eq!(slot.label(1, Lang::En), "Kopfhörer");
    }

    #[test]
    fn a_saved_setup_comes_back_as_it_was() {
        let options = MpvOptions {
            binary: "mpv-is-not-needed-here".into(),
            ..MpvOptions::default()
        };
        let player = Player::new(options).unwrap();
        player.add_slot(false).unwrap();
        player.add_slot(false).unwrap();
        player.set_name(2, "Kopfhörer").unwrap();
        player.set_device(2, "pipewire/headset").unwrap();
        player.set_volume(2, 40.0).unwrap();
        player.set_muted(1, true).unwrap();
        player.set_offset(1, -250.0).unwrap();
        player.move_slot(0, 1).unwrap();
        let saved = player.setup();
        assert_eq!(saved.master, 1);
        assert_eq!(saved.outputs.len(), 3);

        let other = Player::new(MpvOptions {
            binary: "mpv-is-not-needed-here".into(),
            ..MpvOptions::default()
        })
        .unwrap();
        let state = other.apply_setup(&saved).unwrap();
        assert_eq!(other.setup(), saved);
        assert_eq!(state.master, 1);
        assert_eq!(state.slots[2].name.as_deref(), Some("Kopfhörer"));
        assert_eq!(state.slots[0].offset_ms, -250.0);
        assert!(state.notice.is_none());
    }

    #[test]
    fn a_setup_from_a_file_is_brought_into_bounds() {
        let options = MpvOptions {
            binary: "mpv-is-not-needed-here".into(),
            ..MpvOptions::default()
        };
        let player = Player::new(options).unwrap();
        let wild = Setup {
            master: 7,
            outputs: vec![OutputSetup {
                volume: 900.0,
                offset_ms: f64::NAN,
                device: "  ".to_string(),
                name: Some("   ".to_string()),
                source: Some("av://lavfi:anullsrc".to_string()),
                ..OutputSetup::default()
            }],
            ..Setup::default()
        };
        let state = player.apply_setup(&wild).unwrap();
        // Never without an output, and the main one is among them.
        assert_eq!((state.slots.len(), state.master), (MIN_SLOTS, MASTER));
        assert_eq!(state.slots[0].volume, 100.0);
        assert_eq!(state.slots[0].device, AUTO_DEVICE);
        assert!(state.slots[0].name.is_none());
        // Only files and network streams are opened, also from a saved setup.
        assert!(state.slots[0].path.is_none());
        assert!(state.notice.is_some_and(|notice| notice.contains("av://")));
        let many = Setup {
            outputs: vec![OutputSetup::default(); MAX_SLOTS + 3],
            ..Setup::default()
        };
        assert_eq!(player.apply_setup(&many).unwrap().slots.len(), MAX_SLOTS);
    }

    #[test]
    fn every_output_has_its_own_gentle_melody() {
        let melodies: Vec<String> = (0..MAX_SLOTS).map(test_melody).collect();
        for (index, melody) in melodies.iter().enumerate() {
            assert!(
                melody.starts_with("av://lavfi:aevalsrc='0.16*("),
                "{melody}"
            );
            assert!(melody.ends_with(":s=48000"), "{melody}");
            for other in &melodies[index + 1..] {
                assert_ne!(melody, other);
            }
        }
        assert_eq!(test_melody(MAX_SLOTS), melodies[0], "indexes wrap around");
        // Three notes: the last starts at 0.48 s and rings for 0.9 s.
        assert!(melodies[0].ends_with(":d=1.38:s=48000"), "{}", melodies[0]);
        for melody in TEST_MELODIES {
            assert!(
                melody.iter().all(|f| (200.0..=530.0).contains(f)),
                "no shrill notes"
            );
        }
    }
}
