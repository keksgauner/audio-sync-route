//! The two outputs and what keeps them together.
//!
//! Each output is its own mpv instance, because one mpv plays to one device.
//! The first output is the master: it shows the picture and sets the clock.
//! Every other output follows the master's audio clock (see `sync`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Value, json};

use crate::error::{AppError, Result};
use crate::mpv::process::{Mpv, locate_binary};
use crate::mpv::protocol::{
    AUTO_DEVICE, AudioTrack, OutputDevice, has_video, parse_audio_tracks, parse_devices,
};
use crate::source::Source;
use crate::sync::{Correction, SEEK_LEAD, correction, follower_active, follower_target};

/// Index of the output that sets the clock.
pub const MASTER: usize = 0;
/// Index of the first following output.
pub const FOLLOWER: usize = 1;
/// The app always has at least this many outputs.
pub const MIN_SLOTS: usize = 2;
pub const MAX_SLOTS: usize = 8;

/// How often the follower is checked against the master.
const TICK: Duration = Duration::from_millis(100);
/// After a seek the follower's clock is unreliable for this long.
const SETTLE: Duration = Duration::from_millis(400);
const LOAD_TIMEOUT: Duration = Duration::from_secs(20);
/// Streams may need a moment for the connection and the first data.
const STREAM_LOAD_TIMEOUT: Duration = Duration::from_secs(30);
/// A stream whose length grows by more than this after loading is live.
const LIVE_GROWTH: f64 = 0.5;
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
    /// A window of the app that the first output draws the picture into.
    /// Without one mpv opens a window of its own.
    pub video_window: Option<u64>,
}

impl Default for MpvOptions {
    fn default() -> Self {
        Self {
            binary: locate_binary(),
            extra_args: Vec::new(),
            video_window: None,
        }
    }
}

struct Slot {
    source: Option<Source>,
    track: Option<i64>,
    device: String,
    /// 0..=100
    volume: f64,
    muted: bool,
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
    /// first output's if both play the same stream.
    base: f64,
    /// A stream without a fixed end; its length keeps growing.
    live: bool,
    /// The playback speed last sent to mpv.
    speed: f64,
    /// Delay relative to the master in ms; negative plays earlier. Unused for the master.
    offset_ms: f64,
    /// How far this output currently is from where it should be, in ms.
    drift_ms: Option<f64>,
    /// After a seek this output's clock is unreliable until then.
    settle_until: Instant,
}

impl Slot {
    fn new() -> Self {
        Self {
            source: None,
            track: None,
            device: AUTO_DEVICE.to_string(),
            volume: 100.0,
            muted: false,
            mpv: None,
            tracks: Vec::new(),
            has_video: false,
            duration: None,
            start: 0.0,
            base: 0.0,
            live: false,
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

    fn is_stream(&self) -> bool {
        self.source.as_ref().is_some_and(Source::is_stream)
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
            let known = self.duration.unwrap_or(0.0);
            if duration > known + LIVE_GROWTH {
                self.live = true;
            }
            if duration > known {
                self.duration = Some(duration);
            }
        }
    }

    fn state(&self) -> SlotState {
        SlotState {
            path: self.source.as_ref().map(Source::text),
            file_name: self.source.as_ref().map(Source::name),
            is_stream: self.is_stream(),
            tracks: self.tracks.clone(),
            track: self.track,
            device: self.device.clone(),
            volume: self.volume,
            muted: self.muted,
            has_video: self.has_video,
            duration: self.duration,
            offset_ms: self.offset_ms,
            drift_ms: self.drift_ms,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SlotState {
    /// The file's path or the stream's address.
    pub path: Option<String>,
    /// A short name for display.
    pub file_name: Option<String>,
    pub is_stream: bool,
    pub tracks: Vec<AudioTrack>,
    pub track: Option<i64>,
    pub device: String,
    pub volume: f64,
    pub muted: bool,
    pub has_video: bool,
    pub duration: Option<f64>,
    /// Delay relative to the first output in ms; negative plays earlier.
    pub offset_ms: f64,
    /// How far this output currently is from where it should be, in ms.
    pub drift_ms: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerState {
    pub slots: Vec<SlotState>,
    pub playing: bool,
    /// Seconds on the first output's timeline.
    pub position: f64,
    pub duration: f64,
    /// The first output plays a live stream: no fixed end, `duration` grows.
    pub live: bool,
    pub show_video: bool,
    /// Something the user should know, e.g. that the player window was closed.
    pub notice: Option<String>,
}

struct Inner {
    options: MpvOptions,
    slots: Vec<Slot>,
    show_video: bool,
    playing: bool,
    position: f64,
    notice: Option<String>,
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
    mpv.command(&[json!("loadfile"), json!(source)])?;
    if mpv
        .wait_for_event(&["file-loaded", "end-file"], timeout)?
        .as_deref()
        != Some("file-loaded")
    {
        return Ok(None);
    }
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

fn wait_seek(mpv: &mut Mpv) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(2);
    while mpv.get_bool("seeking")?.unwrap_or(false) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

struct FollowOutcome {
    drift: Option<f64>,
    sought: bool,
}

/// One control step for the follower. `master_pos` is the master's audio clock.
fn follow(
    follower: &mut Mpv,
    speed: &mut f64,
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
        set_speed(follower, speed, 1.0)?;
        follower.seek(base + target + SEEK_LEAD)?;
        follower.set("pause", false)?;
        return Ok(FollowOutcome {
            drift: None,
            sought: true,
        });
    }
    if settling {
        return Ok(idle);
    }
    let Some(position) = follower.get_f64("audio-pts")? else {
        return Ok(idle);
    };
    let position = position - base;
    match correction(position, target) {
        Correction::Speed(wanted) => {
            set_speed(follower, speed, wanted)?;
            Ok(FollowOutcome {
                drift: Some(position - target),
                sought: false,
            })
        }
        Correction::Seek(to) => {
            set_speed(follower, speed, 1.0)?;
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

    fn spawn_args(&self, index: usize, source: &Source) -> Vec<String> {
        let slot = &self.slots[index];
        let video = index == MASTER && self.show_video;
        let mut args = vec![
            format!("--audio-device={}", slot.device),
            format!("--volume={}", slot.volume),
            format!("--mute={}", if slot.muted { "yes" } else { "no" }),
            format!("--vid={}", if video { "auto" } else { "no" }),
            // Cover art must not open a window.
            "--audio-display=no".to_string(),
            "--title=AudioRoute – Bild".to_string(),
        ];
        if let Some(window) = self.options.video_window.filter(|_| index == MASTER) {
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
        if source.is_stream() {
            // Keep the stream's own timestamps, see `Slot::start`.
            args.push("--rebase-start-time=no".to_string());
            // Give up on a dead address before the user does.
            args.push("--network-timeout=15".to_string());
        }
        args.extend(self.options.extra_args.iter().cloned());
        args
    }

    /// Sets every output's timeline zero. Outputs on the same stream as the
    /// first one share its zero; all others count from their own start.
    fn rebase(&mut self) {
        let master_start = self.slots[MASTER].start;
        let master_source = self.slots[MASTER].source.clone();
        for slot in &mut self.slots {
            slot.base = if slot.is_stream() && slot.source == master_source {
                master_start
            } else {
                slot.start
            };
        }
    }

    fn pause_all(&mut self) {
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

    fn load(&mut self, index: usize, source: &Source, wanted_track: Option<i64>) -> Result<()> {
        self.check_slot(index)?;
        self.pause_all();
        // The old choice must not count as taken when the same output reloads.
        self.slots[index].track = None;
        let shown = source.name();
        let timeout = if source.is_stream() {
            STREAM_LOAD_TIMEOUT
        } else {
            LOAD_TIMEOUT
        };
        let mut mpv = Mpv::spawn(&self.options.binary, &self.spawn_args(index, source))?;
        let Some(duration) = load_file(&mut mpv, &source.location(), timeout)? else {
            return Err(if source.is_stream() {
                AppError::StreamFailed(shown)
            } else {
                AppError::Unreadable(source.text())
            });
        };
        let start = if source.is_stream() {
            mpv.get_f64("demuxer-start-time")?.unwrap_or(0.0)
        } else {
            0.0
        };
        let track_list = mpv.get("track-list")?.unwrap_or(Value::Null);
        let tracks = parse_audio_tracks(&track_list);
        let preferred = mpv.get("aid")?.and_then(|id| id.as_i64());
        let track = wanted_track
            .filter(|id| tracks.iter().any(|t| t.id == *id))
            .or_else(|| self.default_track(index, source, &tracks, preferred));
        let Some(track) = track else {
            return Err(AppError::NoAudio(shown));
        };
        mpv.set("aid", track)?;
        mpv.set("pause", true)?;

        let slot = &mut self.slots[index];
        slot.source = Some(source.clone());
        slot.track = Some(track);
        slot.has_video = has_video(&track_list);
        slot.tracks = tracks;
        slot.duration = Some(duration);
        slot.start = start;
        slot.live = false;
        slot.speed = 1.0;
        slot.drift_ms = None;
        slot.mpv = Some(mpv);
        self.rebase();
        if index == MASTER {
            self.position = 0.0;
        }
        self.notice = None;
        Ok(())
    }

    /// Restarts instances that are gone (their window was closed) at the old position.
    fn ensure_loaded(&mut self) -> Result<()> {
        let resume_at = self.position;
        for index in 0..self.slots.len() {
            if self.slots[index].mpv.is_some() {
                continue;
            }
            let Some(source) = self.slots[index].source.clone() else {
                continue;
            };
            let track = self.slots[index].track;
            self.load(index, &source, track)?;
            // A live stream has moved on; it resumes where it is now.
            if index == MASTER && resume_at > 0.0 && !self.slots[MASTER].is_stream() {
                if let Some(mpv) = self.slots[MASTER].mpv.as_mut() {
                    mpv.seek(resume_at)?;
                    wait_seek(mpv)?;
                }
                self.position = resume_at;
            }
        }
        Ok(())
    }

    fn play(&mut self) -> Result<()> {
        self.ensure_loaded()?;
        let (master_slot, followers) = self.slots.split_at_mut(FOLLOWER);
        let master_base = master_slot[MASTER].base;
        let master = master_slot[MASTER]
            .mpv
            .as_mut()
            .ok_or(AppError::NothingLoaded)?;
        if master.get_bool("eof-reached")?.unwrap_or(false) {
            master.seek(master_base)?;
            wait_seek(master)?;
        }
        let mut position = master.get_f64("time-pos")?.unwrap_or(master_base) - master_base;
        // Outputs that joined a live stream later have nothing before their own
        // start. Begin where all of them have sound.
        let lead = followers
            .iter()
            .filter(|slot| slot.mpv.is_some())
            .map(Slot::shift)
            .fold(0.0, f64::max);
        if position < lead {
            master.seek(master_base + lead)?;
            wait_seek(master)?;
            position = lead;
        }

        // Line the followers up first so all start from rest together. Trouble
        // with a follower must not keep the others from playing.
        let mut ready = Vec::new();
        for (index, slot) in followers.iter_mut().enumerate() {
            slot.refresh_duration();
            let target = follower_target(position, slot.offset_ms);
            let covered = slot.covers(target);
            let base = slot.base;
            let Some(follower) = slot.mpv.as_mut() else {
                continue;
            };
            let prepared = set_speed(follower, &mut slot.speed, 1.0)
                .and_then(|()| follower.seek(base + target))
                .and_then(|()| wait_seek(follower));
            if prepared.is_ok() && covered {
                ready.push(index);
            }
        }
        master.set("pause", false)?;
        let settle_until = Instant::now() + SETTLE;
        for (index, slot) in followers.iter_mut().enumerate() {
            slot.settle_until = settle_until;
            if ready.contains(&index)
                && let Some(follower) = slot.mpv.as_mut()
            {
                let _ = follower.set("pause", false);
            }
        }
        self.playing = true;
        self.position = position;
        self.notice = None;
        Ok(())
    }

    fn seek(&mut self, seconds: f64) -> Result<()> {
        let (master_slot, followers) = self.slots.split_at_mut(FOLLOWER);
        let master_slot = &mut master_slot[MASTER];
        master_slot.refresh_duration();
        let seconds = seconds.clamp(0.0, master_slot.duration.unwrap_or(0.0));
        let master_base = master_slot.base;
        let master = master_slot.mpv.as_mut().ok_or(AppError::NothingLoaded)?;
        master.seek(master_base + seconds)?;
        let settle_until = Instant::now() + SETTLE;
        for slot in followers {
            let base = slot.base;
            if let Some(follower) = slot.mpv.as_mut() {
                let _ = follower.seek(base + follower_target(seconds, slot.offset_ms));
            }
            slot.settle_until = settle_until;
        }
        self.position = seconds;
        Ok(())
    }

    fn sync_step(&mut self) -> Result<()> {
        let now = Instant::now();
        let (master_slot, followers) = self.slots.split_at_mut(FOLLOWER);
        master_slot[MASTER].refresh_duration();
        let master_base = master_slot[MASTER].base;
        let Some(master) = master_slot[MASTER].mpv.as_mut() else {
            return Ok(());
        };
        let paused = master.get_bool("pause")?.unwrap_or(true);
        let ended = master.get_bool("eof-reached")?.unwrap_or(false);
        // The audio clock is finer than `time-pos`, which only moves once per video frame.
        let position = match master.get_f64("audio-pts")? {
            Some(position) => position,
            None => master.get_f64("time-pos")?.unwrap_or(master_base),
        } - master_base;
        let playing = !paused && !ended;
        self.position = position;
        self.playing = playing;

        for (index, slot) in followers.iter_mut().enumerate() {
            slot.drift_ms = None;
            slot.refresh_duration();
            let target = follower_target(position, slot.offset_ms);
            let active = playing && slot.covers(target);
            let base = slot.base;
            let Some(follower) = slot.mpv.as_mut() else {
                continue;
            };
            let outcome = follow(
                follower,
                &mut slot.speed,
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
                Err(_) => {
                    slot.unload();
                    self.notice = Some(format!(
                        "Ausgabe {} wurde beendet. „Wiedergabe“ startet sie neu.",
                        index + FOLLOWER + 1
                    ));
                }
            }
        }
        Ok(())
    }

    fn tick(&mut self) {
        if self.slots[MASTER].mpv.is_none() {
            return;
        }
        if self.sync_step().is_err() {
            // The master is gone, usually because its window was closed.
            for slot in &mut self.slots {
                slot.unload();
            }
            self.playing = false;
            self.notice = Some(
                "Das Wiedergabefenster wurde geschlossen. „Wiedergabe“ öffnet es wieder."
                    .to_string(),
            );
        }
    }

    fn state(&self) -> PlayerState {
        PlayerState {
            slots: self.slots.iter().map(Slot::state).collect(),
            playing: self.playing,
            position: self.position,
            duration: self.slots[MASTER].duration.unwrap_or(0.0),
            live: self.slots[MASTER].live,
            show_video: self.show_video,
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
}

fn publish(snapshot: &Mutex<PlayerState>, state: PlayerState) {
    *snapshot.lock().unwrap_or_else(PoisonError::into_inner) = state;
}

fn lock(inner: &Mutex<Inner>) -> MutexGuard<'_, Inner> {
    // A panic elsewhere must not take the player down with it.
    inner.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Player {
    pub fn new(options: MpvOptions) -> Result<Self> {
        let inner = Arc::new(Mutex::new(Inner {
            options,
            slots: (0..MIN_SLOTS).map(|_| Slot::new()).collect(),
            show_video: true,
            playing: false,
            position: 0.0,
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
                    publish(&ticker_snapshot, inner.state());
                }
            })
            .map_err(AppError::Spawn)?;
        Ok(Self {
            inner,
            snapshot,
            stop,
        })
    }

    fn with<T>(&self, action: impl FnOnce(&mut Inner) -> Result<T>) -> Result<PlayerState> {
        let mut inner = lock(&self.inner);
        let outcome = action(&mut inner);
        // Also after a failure: part of the action may have taken effect.
        let state = inner.state();
        publish(&self.snapshot, state.clone());
        outcome.map(|_| state)
    }

    pub fn state(&self) -> PlayerState {
        self.snapshot
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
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
        self.with(|inner| inner.load(slot, &source, None))
    }

    pub fn clear(&self, slot: usize) -> Result<PlayerState> {
        self.with(|inner| {
            inner.check_slot(slot)?;
            if slot == MASTER {
                inner.pause_all();
                inner.position = 0.0;
            }
            inner.slots[slot].unload();
            inner.slots[slot].source = None;
            inner.slots[slot].track = None;
            inner.rebase();
            Ok(())
        })
    }

    pub fn set_track(&self, slot: usize, track: i64) -> Result<PlayerState> {
        self.with(|inner| {
            inner.check_slot(slot)?;
            let slot = &mut inner.slots[slot];
            if !slot.tracks.iter().any(|t| t.id == track) {
                return Err(AppError::Mpv(format!("Tonspur {track} gibt es nicht")));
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
            let slot = &mut inner.slots[slot];
            if let Some(mpv) = slot.mpv.as_mut() {
                mpv.set("audio-device", device)?;
            }
            slot.device = device.to_string();
            Ok(())
        })
    }

    /// `volume` is 0..=100.
    pub fn set_volume(&self, slot: usize, volume: f64) -> Result<PlayerState> {
        self.with(|inner| {
            inner.check_slot(slot)?;
            let slot = &mut inner.slots[slot];
            let volume = if volume.is_finite() {
                volume.clamp(0.0, 100.0)
            } else {
                100.0
            };
            if let Some(mpv) = slot.mpv.as_mut() {
                mpv.set("volume", volume)?;
            }
            slot.volume = volume;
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

    /// Delay of an output relative to the first one in ms; negative plays
    /// earlier. Takes effect on the next sync step. The first output sets the
    /// clock and has no offset.
    pub fn set_offset(&self, slot: usize, offset_ms: f64) -> Result<PlayerState> {
        self.with(|inner| {
            inner.check_slot(slot)?;
            if slot == MASTER {
                return Err(AppError::MasterOffset);
            }
            if offset_ms.is_finite() {
                inner.slots[slot].offset_ms = offset_ms.clamp(-MAX_OFFSET_MS, MAX_OFFSET_MS);
            }
            Ok(())
        })
    }

    /// Adds an output. With `copy` and a file in the first output, the new one
    /// plays the same file on a track no other output uses yet.
    pub fn add_slot(&self, copy: bool) -> Result<PlayerState> {
        self.with(|inner| {
            if inner.slots.len() >= MAX_SLOTS {
                return Err(AppError::TooManySlots(MAX_SLOTS));
            }
            let was_playing = inner.playing;
            inner.slots.push(Slot::new());
            if copy && let Some(path) = inner.slots[MASTER].source.clone() {
                let index = inner.slots.len() - 1;
                // The output exists even if its file fails to load.
                if let Err(error) = inner.load(index, &path, None) {
                    inner.notice = Some(error.to_string());
                }
                if was_playing {
                    inner.play()?;
                }
            }
            Ok(())
        })
    }

    /// Removes an output; later outputs move up. The first output and the last
    /// two cannot be removed.
    pub fn remove_slot(&self, slot: usize) -> Result<PlayerState> {
        self.with(|inner| {
            inner.check_slot(slot)?;
            if slot == MASTER || inner.slots.len() <= MIN_SLOTS {
                return Err(AppError::SlotRequired);
            }
            inner.slots.remove(slot);
            Ok(())
        })
    }

    /// Puts an output at another place in the list; those in between move
    /// over. Output 1 sets the clock and shows the picture, so it stays first.
    pub fn move_slot(&self, from: usize, to: usize) -> Result<PlayerState> {
        self.with(|inner| {
            inner.check_slot(from)?;
            inner.check_slot(to)?;
            if from == MASTER || to == MASTER {
                return Err(AppError::MasterStays);
            }
            let slot = inner.slots.remove(from);
            inner.slots.insert(to, slot);
            Ok(())
        })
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

    /// Sets the app window the first output draws into. Takes effect the next
    /// time that output loads something.
    pub fn set_video_window(&self, window: Option<u64>) {
        lock(&self.inner).options.video_window = window;
    }

    pub fn set_show_video(&self, show: bool) -> Result<PlayerState> {
        self.with(|inner| {
            inner.show_video = show;
            if let Some(mpv) = inner.slots[MASTER].mpv.as_mut() {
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
            if inner.slots[MASTER].mpv.is_some() {
                inner.seek(0.0)?;
            }
            inner.position = 0.0;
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
    pub fn shutdown(&self) {
        self.stop.store(true, Ordering::Relaxed);
        let mut inner = lock(&self.inner);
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
