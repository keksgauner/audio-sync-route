//! The two outputs and what keeps them together.
//!
//! Each output is its own mpv instance, because one mpv plays to one device.
//! Output A is the master: it shows the picture and sets the clock. Output B
//! follows A's audio clock (see `sync`).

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
use crate::sync::{Correction, SEEK_LEAD, correction, follower_active, follower_target};

pub const MASTER: usize = 0;
pub const FOLLOWER: usize = 1;

/// How often the follower is checked against the master.
const TICK: Duration = Duration::from_millis(100);
/// After a seek the follower's clock is unreliable for this long.
const SETTLE: Duration = Duration::from_millis(400);
const LOAD_TIMEOUT: Duration = Duration::from_secs(20);
const POLL: Duration = Duration::from_millis(30);
/// Largest offset in either direction, in ms.
const MAX_OFFSET_MS: f64 = 600_000.0;
const TEST_TONE: &str = "av://lavfi:sine=frequency=660:duration=0.8";

#[derive(Debug, Clone)]
pub struct MpvOptions {
    pub binary: PathBuf,
    /// Appended to every mpv start. Tests use it to run without picture and sound.
    pub extra_args: Vec<String>,
}

impl Default for MpvOptions {
    fn default() -> Self {
        Self {
            binary: locate_binary(),
            extra_args: Vec::new(),
        }
    }
}

struct Slot {
    path: Option<PathBuf>,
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
    /// The playback speed last sent to mpv.
    speed: f64,
}

impl Slot {
    fn new() -> Self {
        Self {
            path: None,
            track: None,
            device: AUTO_DEVICE.to_string(),
            volume: 100.0,
            muted: false,
            mpv: None,
            tracks: Vec::new(),
            has_video: false,
            duration: None,
            speed: 1.0,
        }
    }

    fn unload(&mut self) {
        self.mpv = None;
        self.tracks.clear();
        self.has_video = false;
        self.duration = None;
        self.speed = 1.0;
    }

    fn state(&self) -> SlotState {
        SlotState {
            path: self.path.as_ref().map(|p| p.display().to_string()),
            file_name: self
                .path
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned()),
            tracks: self.tracks.clone(),
            track: self.track,
            device: self.device.clone(),
            volume: self.volume,
            muted: self.muted,
            has_video: self.has_video,
            duration: self.duration,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SlotState {
    pub path: Option<String>,
    pub file_name: Option<String>,
    pub tracks: Vec<AudioTrack>,
    pub track: Option<i64>,
    pub device: String,
    pub volume: f64,
    pub muted: bool,
    pub has_video: bool,
    pub duration: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerState {
    pub slots: [SlotState; 2],
    pub playing: bool,
    /// Seconds on output A's timeline.
    pub position: f64,
    pub duration: f64,
    /// Delay of output B relative to A in ms; negative delays A.
    pub offset_ms: f64,
    /// How far B currently is from where it should be, in ms.
    pub drift_ms: Option<f64>,
    pub show_video: bool,
    /// Something the user should know, e.g. that the player window was closed.
    pub notice: Option<String>,
}

struct Inner {
    options: MpvOptions,
    slots: [Slot; 2],
    offset_ms: f64,
    show_video: bool,
    playing: bool,
    position: f64,
    drift_ms: Option<f64>,
    settle_until: Instant,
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
fn load_file(mpv: &mut Mpv, source: &str) -> Result<Option<f64>> {
    mpv.command(&[json!("loadfile"), json!(source)])?;
    if mpv
        .wait_for_event(&["file-loaded", "end-file"], LOAD_TIMEOUT)?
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
    duration: f64,
    playing: bool,
    master_pos: f64,
    offset_ms: f64,
    settling: bool,
) -> Result<FollowOutcome> {
    let idle = FollowOutcome {
        drift: None,
        sought: false,
    };
    let target = follower_target(master_pos, offset_ms);
    let paused = follower.get_bool("pause")?.unwrap_or(true);
    if !(playing && follower_active(target, duration)) {
        if !paused {
            follower.set("pause", true)?;
        }
        return Ok(idle);
    }
    if paused {
        // Joining in: after a pause, or once the offset has run out.
        set_speed(follower, speed, 1.0)?;
        follower.seek(target + SEEK_LEAD)?;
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
            follower.seek(to)?;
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

    fn spawn_args(&self, index: usize) -> Vec<String> {
        let slot = &self.slots[index];
        let video = index == MASTER && self.show_video;
        let mut args = vec![
            format!("--audio-device={}", slot.device),
            format!("--volume={}", slot.volume),
            format!("--mute={}", if slot.muted { "yes" } else { "no" }),
            format!("--vid={}", if video { "auto" } else { "no" }),
            // Cover art must not open a window.
            "--audio-display=no".to_string(),
            "--title=Audio Syncer – Bild".to_string(),
        ];
        args.extend(self.options.extra_args.iter().cloned());
        args
    }

    fn pause_all(&mut self) {
        for slot in &mut self.slots {
            if let Some(mpv) = slot.mpv.as_mut() {
                let _ = mpv.set("pause", true);
            }
        }
        self.playing = false;
        self.drift_ms = None;
    }

    /// Track to start with: output B takes a different one than A if it plays the same file.
    fn default_track(&self, index: usize, path: &Path, tracks: &[AudioTrack]) -> Option<i64> {
        let master = &self.slots[MASTER];
        if index == FOLLOWER
            && master.path.as_deref() == Some(path)
            && let Some(other) = tracks.iter().find(|t| Some(t.id) != master.track)
        {
            return Some(other.id);
        }
        tracks.first().map(|t| t.id)
    }

    fn load(&mut self, index: usize, path: &Path, wanted_track: Option<i64>) -> Result<()> {
        self.check_slot(index)?;
        self.pause_all();
        let shown = path.display().to_string();
        let mut mpv = Mpv::spawn(&self.options.binary, &self.spawn_args(index))?;
        let Some(duration) = load_file(&mut mpv, &shown)? else {
            return Err(AppError::Unreadable(shown));
        };
        let track_list = mpv.get("track-list")?.unwrap_or(Value::Null);
        let tracks = parse_audio_tracks(&track_list);
        let track = wanted_track
            .filter(|id| tracks.iter().any(|t| t.id == *id))
            .or_else(|| self.default_track(index, path, &tracks));
        let Some(track) = track else {
            return Err(AppError::NoAudio(shown));
        };
        mpv.set("aid", track)?;
        mpv.set("pause", true)?;

        let slot = &mut self.slots[index];
        slot.path = Some(path.to_path_buf());
        slot.track = Some(track);
        slot.has_video = has_video(&track_list);
        slot.tracks = tracks;
        slot.duration = Some(duration);
        slot.speed = 1.0;
        slot.mpv = Some(mpv);
        if index == MASTER {
            self.position = 0.0;
        }
        self.notice = None;
        Ok(())
    }

    /// Restarts instances that are gone (their window was closed) at the old position.
    fn ensure_loaded(&mut self) -> Result<()> {
        let resume_at = self.position;
        for index in [MASTER, FOLLOWER] {
            if self.slots[index].mpv.is_some() {
                continue;
            }
            let Some(path) = self.slots[index].path.clone() else {
                continue;
            };
            let track = self.slots[index].track;
            self.load(index, &path, track)?;
            if index == MASTER && resume_at > 0.0 {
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
        let offset_ms = self.offset_ms;
        let [master_slot, follower_slot] = &mut self.slots;
        let master = master_slot.mpv.as_mut().ok_or(AppError::NothingLoaded)?;
        if master.get_bool("eof-reached")?.unwrap_or(false) {
            master.seek(0.0)?;
            wait_seek(master)?;
        }
        let position = master.get_f64("time-pos")?.unwrap_or(0.0);

        // Line the follower up first so both start from rest together. Trouble
        // with the follower must not keep the master from playing.
        let mut start_follower = false;
        if let Some(follower) = follower_slot.mpv.as_mut() {
            let target = follower_target(position, offset_ms);
            let prepared = set_speed(follower, &mut follower_slot.speed, 1.0)
                .and_then(|()| follower.seek(target))
                .and_then(|()| wait_seek(follower));
            start_follower =
                prepared.is_ok() && follower_active(target, follower_slot.duration.unwrap_or(0.0));
        }
        master.set("pause", false)?;
        if start_follower && let Some(follower) = follower_slot.mpv.as_mut() {
            let _ = follower.set("pause", false);
        }
        self.playing = true;
        self.position = position;
        self.settle_until = Instant::now() + SETTLE;
        self.notice = None;
        Ok(())
    }

    fn seek(&mut self, seconds: f64) -> Result<()> {
        let offset_ms = self.offset_ms;
        let [master_slot, follower_slot] = &mut self.slots;
        let master = master_slot.mpv.as_mut().ok_or(AppError::NothingLoaded)?;
        let seconds = seconds.clamp(0.0, master_slot.duration.unwrap_or(0.0));
        master.seek(seconds)?;
        if let Some(follower) = follower_slot.mpv.as_mut() {
            let _ = follower.seek(follower_target(seconds, offset_ms));
        }
        self.position = seconds;
        self.settle_until = Instant::now() + SETTLE;
        Ok(())
    }

    fn sync_step(&mut self) -> Result<()> {
        let offset_ms = self.offset_ms;
        let settling = Instant::now() < self.settle_until;
        let [master_slot, follower_slot] = &mut self.slots;
        let Some(master) = master_slot.mpv.as_mut() else {
            return Ok(());
        };
        let paused = master.get_bool("pause")?.unwrap_or(true);
        let ended = master.get_bool("eof-reached")?.unwrap_or(false);
        // The audio clock is finer than `time-pos`, which only moves once per video frame.
        let position = match master.get_f64("audio-pts")? {
            Some(position) => position,
            None => master.get_f64("time-pos")?.unwrap_or(0.0),
        };
        let playing = !paused && !ended;
        self.position = position;
        self.playing = playing;
        self.drift_ms = None;

        let Some(follower) = follower_slot.mpv.as_mut() else {
            return Ok(());
        };
        let outcome = follow(
            follower,
            &mut follower_slot.speed,
            follower_slot.duration.unwrap_or(0.0),
            playing,
            position,
            offset_ms,
            settling,
        );
        match outcome {
            Ok(outcome) => {
                self.drift_ms = outcome.drift.map(|seconds| seconds * 1000.0);
                if outcome.sought {
                    self.settle_until = Instant::now() + SETTLE;
                }
            }
            Err(_) => {
                follower_slot.unload();
                self.notice =
                    Some("Ausgabe B wurde beendet. „Wiedergabe“ startet sie neu.".to_string());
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
            self.drift_ms = None;
            self.notice = Some(
                "Das Wiedergabefenster wurde geschlossen. „Wiedergabe“ öffnet es wieder."
                    .to_string(),
            );
        }
    }

    fn state(&self) -> PlayerState {
        PlayerState {
            slots: [self.slots[MASTER].state(), self.slots[FOLLOWER].state()],
            playing: self.playing,
            position: self.position,
            duration: self.slots[MASTER].duration.unwrap_or(0.0),
            offset_ms: self.offset_ms,
            drift_ms: self.drift_ms,
            show_video: self.show_video,
            notice: self.notice.clone(),
        }
    }
}

pub struct Player {
    inner: Arc<Mutex<Inner>>,
    stop: Arc<AtomicBool>,
}

fn lock(inner: &Mutex<Inner>) -> MutexGuard<'_, Inner> {
    // A panic elsewhere must not take the player down with it.
    inner.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Player {
    pub fn new(options: MpvOptions) -> Result<Self> {
        let inner = Arc::new(Mutex::new(Inner {
            options,
            slots: [Slot::new(), Slot::new()],
            offset_ms: 0.0,
            show_video: true,
            playing: false,
            position: 0.0,
            drift_ms: None,
            settle_until: Instant::now(),
            notice: None,
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let (ticker_inner, ticker_stop) = (Arc::clone(&inner), Arc::clone(&stop));
        thread::Builder::new()
            .name("sync".to_string())
            .spawn(move || {
                while !ticker_stop.load(Ordering::Relaxed) {
                    thread::sleep(TICK);
                    lock(&ticker_inner).tick();
                }
            })
            .map_err(AppError::Spawn)?;
        Ok(Self { inner, stop })
    }

    fn with<T>(&self, action: impl FnOnce(&mut Inner) -> Result<T>) -> Result<PlayerState> {
        let mut inner = lock(&self.inner);
        action(&mut inner)?;
        Ok(inner.state())
    }

    pub fn state(&self) -> PlayerState {
        lock(&self.inner).state()
    }

    fn options(&self) -> MpvOptions {
        lock(&self.inner).options.clone()
    }

    /// Loads a file into an output and picks a starting audio track.
    pub fn load(&self, slot: usize, path: &Path) -> Result<PlayerState> {
        self.with(|inner| inner.load(slot, path, None))
    }

    pub fn clear(&self, slot: usize) -> Result<PlayerState> {
        self.with(|inner| {
            inner.check_slot(slot)?;
            if slot == MASTER {
                inner.pause_all();
                inner.position = 0.0;
            }
            inner.slots[slot].unload();
            inner.slots[slot].path = None;
            inner.slots[slot].track = None;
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

    /// Delay of output B relative to A in ms; negative delays A. Takes effect
    /// on the next sync step.
    pub fn set_offset(&self, offset_ms: f64) -> Result<PlayerState> {
        self.with(|inner| {
            if offset_ms.is_finite() {
                inner.offset_ms = offset_ms.clamp(-MAX_OFFSET_MS, MAX_OFFSET_MS);
            }
            Ok(())
        })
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

    /// Plays a short tone on `device`. Fails if the device cannot be opened.
    pub fn test_device(&self, device: &str) -> Result<()> {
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
        if load_file(&mut mpv, TEST_TONE)?.is_none() {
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
