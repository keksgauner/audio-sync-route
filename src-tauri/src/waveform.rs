//! Waveforms for the clips on the timeline.
//!
//! mpv decodes a file's audio track as fast as it can into a small raw file
//! (mono, 8 kHz, 8 bit). That is cut into pieces of 25 ms; the loudest sample
//! of each piece is its peak. A film of an hour and a half takes some twenty
//! seconds, so the work runs in the background, one file at a time, and the
//! result is kept in the app's cache folder for the next time.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};

use serde::Serialize;

use crate::mpv::process::{fetched_args, reach_this_machine, stream_args};
use crate::source::Source;

/// Length of the piece of sound behind one peak, in ms.
pub const BUCKET_MS: u32 = 25;
const SAMPLE_RATE: u32 = 8000;
const SAMPLES_PER_BUCKET: usize = (SAMPLE_RATE * BUCKET_MS / 1000) as usize;
/// Start of a cache file; the digit is the format's version.
const MAGIC: &[u8; 5] = b"ASRW1";
/// Waveforms kept in memory before the finished ones are let go again.
const MAX_ENTRIES: usize = 24;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// What the interface gets when it asks for an output's waveform.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum WaveformState {
    /// There is none: a stream, nothing loaded, or the file could not be read.
    None,
    /// It is being worked out; ask again.
    Pending,
    /// `peaks` is base64 of one byte per piece of `bucket_ms`: 0 silent, 255 full.
    #[serde(rename_all = "camelCase")]
    Ready { bucket_ms: u32, peaks: Arc<str> },
}

type Key = (PathBuf, i64);

enum Entry {
    Pending,
    Ready(Arc<str>),
    Failed,
}

struct Shared {
    entries: Mutex<HashMap<Key, Entry>>,
    cache_dir: Mutex<Option<PathBuf>>,
    /// Held while one file is decoded, so that only one is at a time.
    turn: Mutex<()>,
    stop: AtomicBool,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Works out waveforms in the background and remembers them.
#[derive(Clone)]
pub struct Waveforms(Arc<Shared>);

impl Default for Waveforms {
    fn default() -> Self {
        Self(Arc::new(Shared {
            entries: Mutex::new(HashMap::new()),
            cache_dir: Mutex::new(None),
            turn: Mutex::new(()),
            stop: AtomicBool::new(false),
        }))
    }
}

impl Waveforms {
    /// Where finished waveforms are kept between sessions.
    pub fn set_cache_dir(&self, dir: PathBuf) {
        *lock(&self.0.cache_dir) = Some(dir);
    }

    /// The waveform of `track` in the file at `path`. The first call starts
    /// the work and says `Pending`; `mpv` is the player that decodes.
    pub fn get(&self, mpv: &Path, path: &Path, track: i64) -> WaveformState {
        let key = (path.to_path_buf(), track);
        let mut entries = lock(&self.0.entries);
        match entries.get(&key) {
            Some(Entry::Ready(peaks)) => {
                return WaveformState::Ready {
                    bucket_ms: BUCKET_MS,
                    peaks: Arc::clone(peaks),
                };
            }
            Some(Entry::Pending) => return WaveformState::Pending,
            Some(Entry::Failed) => return WaveformState::None,
            None => {}
        }
        if entries.len() >= MAX_ENTRIES {
            entries.retain(|_, entry| matches!(entry, Entry::Pending));
        }
        entries.insert(key.clone(), Entry::Pending);
        drop(entries);

        let shared = Arc::clone(&self.0);
        let mpv = mpv.to_path_buf();
        let started = thread::Builder::new()
            .name("waveform".to_string())
            .spawn(move || {
                let entry = match produce(&shared, &mpv, &key.0, key.1) {
                    Some(peaks) => Entry::Ready(base64(&peaks).into()),
                    None => Entry::Failed,
                };
                lock(&shared.entries).insert(key, entry);
            });
        if started.is_err() {
            return WaveformState::None;
        }
        WaveformState::Pending
    }

    /// Ends the work in progress; its mpv must not outlive the app.
    pub fn stop(&self) {
        self.0.stop.store(true, Ordering::Relaxed);
    }
}

/// From the cache if the file is still the same, otherwise decoded now.
fn produce(shared: &Shared, mpv: &Path, path: &Path, track: i64) -> Option<Vec<u8>> {
    let key = track_key(path, track)?;
    let cache_dir = lock(&shared.cache_dir).clone();
    let cached = cache_dir
        .as_ref()
        .map(|dir| dir.join(format!("{key}.wave")));
    if let Some(peaks) = cached.as_deref().and_then(read_cache) {
        return Some(peaks);
    }

    let _turn = lock(&shared.turn);
    if shared.stop.load(Ordering::Relaxed) {
        return None;
    }
    let scratch = cache_dir.clone().unwrap_or_else(std::env::temp_dir);
    fs::create_dir_all(&scratch).ok()?;
    let raw = scratch.join(format!(
        "audio-sync-route-wave-{}-{}.raw",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let peaks = decode(
        &|| shared.stop.load(Ordering::Relaxed),
        mpv,
        &Input::of(&Source::file(path), None),
        track,
        &raw,
        &PEAK_SOUND,
    )
    .and_then(|()| reduce_file(&raw).ok());
    let _ = fs::remove_file(&raw);
    let peaks = peaks?;
    if let Some(file) = cached {
        // Only a cache: if it cannot be written, the waveform is worked out again next time.
        let _ = write_cache(&file, &peaks);
    }
    Some(peaks)
}

/// The kind of sound mpv is asked to write into a file.
pub(crate) struct Sound {
    /// With a WAV header, so that a browser can play the file.
    pub wave_header: bool,
    /// mpv's name of the sample format.
    pub format: &'static str,
    pub channels: &'static str,
    pub rate: u32,
}

/// Coarse and small: only the loudness is of interest.
const PEAK_SOUND: Sound = Sound {
    wave_header: false,
    format: "u8",
    channels: "mono",
    rate: SAMPLE_RATE,
};

/// What mpv opens to decode it, and the options that takes.
pub(crate) struct Input {
    location: String,
    args: Vec<String>,
}

impl Input {
    /// `ytdl` is the yt-dlp for streams.
    pub fn of(source: &Source, ytdl: Option<&Path>) -> Self {
        Self {
            location: source.location(),
            args: if source.is_stream() {
                stream_args(ytdl)
            } else {
                Vec::new()
            },
        }
    }

    /// A video the app has fetched, or is fetching, at `location`.
    pub fn fetched(location: String) -> Self {
        Self {
            location,
            args: fetched_args(),
        }
    }
}

/// Lets mpv write the track as sound into `raw`, as fast as it can decode.
/// `None` if that failed or `stopped` said so, as it does when the app closes.
pub(crate) fn decode(
    stopped: &dyn Fn() -> bool,
    mpv: &Path,
    input: &Input,
    track: i64,
    raw: &Path,
    sound: &Sound,
) -> Option<()> {
    let mut command = Command::new(mpv);
    crate::tools::keep_quiet(&mut command, mpv);
    command
        .arg("--no-config")
        .arg("--no-terminal")
        .arg("--vid=no")
        .arg("--sid=no")
        .arg(format!("--aid={track}"))
        // Writes to a file instead of a device, and as fast as it can decode.
        .arg("--ao=pcm")
        .arg(format!("--ao-pcm-file={}", raw.display()))
        .arg(format!(
            "--ao-pcm-waveheader={}",
            if sound.wave_header { "yes" } else { "no" }
        ))
        .arg(format!("--audio-format={}", sound.format))
        .arg(format!("--audio-channels={}", sound.channels))
        .arg(format!("--audio-samplerate={}", sound.rate))
        .arg("--keep-open=no")
        .arg("--idle=no");
    command.args(&input.args);
    reach_this_machine(&mut command);
    command.arg(&input.location);
    run(command, stopped)
}

/// Runs a program without a window to its end. `None` if it failed or
/// `stopped` said so; it is ended then.
pub(crate) fn run(mut command: Command, stopped: &dyn Fn() -> bool) -> Option<()> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().ok()?;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success().then_some(()),
            Ok(None) => {}
            Err(_) => {
                end(&mut child);
                return None;
            }
        }
        if stopped() {
            end(&mut child);
            return None;
        }
        thread::sleep(Duration::from_millis(50));
    }
}

/// Ends a program together with what it started: the ready-made yt-dlp is a
/// starter whose real work runs in a second process, which a plain kill of
/// the first would leave behind.
pub(crate) fn end(child: &mut Child) {
    let id = child.id().to_string();
    let mut command = if cfg!(windows) {
        let mut command = Command::new("taskkill");
        command.args(["/T", "/F", "/PID", &id]);
        command
    } else {
        let mut command = Command::new("kill");
        command.arg(&id);
        command
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let _ = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let deadline = Instant::now() + Duration::from_secs(1);
    while matches!(child.try_wait(), Ok(None)) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(20));
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Turns raw sound (unsigned 8 bit, silence at 128) into one peak per bucket.
#[derive(Default)]
struct Reducer {
    peaks: Vec<u8>,
    peak: u8,
    filled: usize,
}

impl Reducer {
    fn feed(&mut self, samples: &[u8]) {
        for sample in samples {
            self.peak = self.peak.max(sample.abs_diff(128));
            self.filled += 1;
            if self.filled == SAMPLES_PER_BUCKET {
                self.close();
            }
        }
    }

    fn close(&mut self) {
        // The largest swing is 128; spread it over the whole byte.
        self.peaks
            .push(u8::try_from(u16::from(self.peak) * 2).unwrap_or(u8::MAX));
        self.peak = 0;
        self.filled = 0;
    }

    fn finish(mut self) -> Vec<u8> {
        if self.filled > 0 {
            self.close();
        }
        self.peaks
    }
}

fn reduce_file(raw: &Path) -> io::Result<Vec<u8>> {
    let mut file = File::open(raw)?;
    let mut reducer = Reducer::default();
    let mut buffer = vec![0_u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            return Ok(reducer.finish());
        }
        reducer.feed(&buffer[..read]);
    }
}

/// FNV-1a: the same on every machine and in every version, unlike std's hasher.
fn fnv1a(parts: &[&[u8]]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for part in parts {
        for byte in part.iter().chain(&[0xff]) {
            hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    hash
}

/// What stands for one audio track of one file as it is now, in 16 hex digits.
/// A changed file has another size or date and so another key. `None` if the
/// file cannot be looked at.
pub(crate) fn track_key(path: &Path, track: i64) -> Option<String> {
    let metadata = fs::metadata(path).ok()?;
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_secs());
    Some(key_of(path, track, metadata.len(), modified))
}

/// The same for a stream: its address stands for it as long as the app runs.
pub(crate) fn stream_key(url: &str, track: i64) -> String {
    let hash = fnv1a(&[b"stream", url.as_bytes(), &track.to_le_bytes()]);
    format!("{hash:016x}")
}

fn key_of(path: &Path, track: i64, size: u64, modified: u64) -> String {
    let hash = fnv1a(&[
        path.to_string_lossy().as_bytes(),
        &track.to_le_bytes(),
        &size.to_le_bytes(),
        &modified.to_le_bytes(),
    ]);
    format!("{hash:016x}")
}

fn read_cache(file: &Path) -> Option<Vec<u8>> {
    let bytes = fs::read(file).ok()?;
    let peaks = bytes.strip_prefix(MAGIC)?;
    let (bucket, peaks) = peaks.split_first_chunk::<4>()?;
    (u32::from_le_bytes(*bucket) == BUCKET_MS).then(|| peaks.to_vec())
}

/// Writes to a temporary file first, so a crash never leaves half a file behind.
fn write_cache(file: &Path, peaks: &[u8]) -> io::Result<()> {
    let mut bytes = Vec::with_capacity(MAGIC.len() + 4 + peaks.len());
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&BUCKET_MS.to_le_bytes());
    bytes.extend_from_slice(peaks);
    let mut temporary = file.to_path_buf().into_os_string();
    temporary.push(".tmp");
    fs::write(&temporary, bytes)?;
    fs::rename(&temporary, file)
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let group = u32::from(chunk[0]) << 16
            | u32::from(chunk.get(1).copied().unwrap_or(0)) << 8
            | u32::from(chunk.get(2).copied().unwrap_or(0));
        for (index, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if index <= chunk.len() {
                text.push(char::from(ALPHABET[(group >> shift) as usize & 63]));
            } else {
                text.push('=');
            }
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cache_name(path: &Path, track: i64, size: u64, modified: u64) -> String {
        format!("{}.wave", key_of(path, track, size, modified))
    }

    #[test]
    fn each_bucket_keeps_its_loudest_sample() {
        let mut reducer = Reducer::default();
        // Silence, then one bucket with a swing down, then half a bucket up.
        reducer.feed(&[128; SAMPLES_PER_BUCKET]);
        let mut second = [128; SAMPLES_PER_BUCKET];
        second[7] = 96;
        // Fed in two parts: buckets do not depend on how the data arrives.
        reducer.feed(&second[..50]);
        reducer.feed(&second[50..]);
        reducer.feed(&[128, 255, 128]);
        assert_eq!(reducer.finish(), [0, 64, 254]);
        // The largest swing there is fills the byte and does not overflow.
        let mut reducer = Reducer::default();
        reducer.feed(&[0]);
        assert_eq!(reducer.finish(), [255]);
        assert!(Reducer::default().finish().is_empty());
    }

    #[test]
    fn base64_as_the_browser_reads_it() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(&[0, 255, 254]), "AP/+");
    }

    #[test]
    fn the_cache_gives_back_what_was_written_and_nothing_else() {
        let dir =
            std::env::temp_dir().join(format!("audio-sync-route-wave-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join(cache_name(Path::new("/filme/film.mkv"), 2, 1000, 5));
        assert_eq!(read_cache(&file), None);
        write_cache(&file, &[1, 2, 250]).unwrap();
        assert_eq!(read_cache(&file), Some(vec![1, 2, 250]));
        assert!(!dir.join(format!("{}.tmp", file.display())).exists());
        // Another format is not read as ours.
        fs::write(&file, b"ASRW0\x19\0\0\0abc").unwrap();
        assert_eq!(read_cache(&file), None);
        fs::write(&file, b"AS").unwrap();
        assert_eq!(read_cache(&file), None);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_changed_file_or_another_track_gets_another_cache_file() {
        let film = Path::new("/filme/film.mkv");
        let name = cache_name(film, 1, 1000, 5);
        assert_eq!(name, cache_name(film, 1, 1000, 5));
        assert!(name.ends_with(".wave") && name.len() == 21);
        assert_ne!(name, cache_name(film, 2, 1000, 5));
        assert_ne!(name, cache_name(film, 1, 1001, 5));
        assert_ne!(name, cache_name(film, 1, 1000, 6));
        assert_ne!(name, cache_name(Path::new("/filme/film2.mkv"), 1, 1000, 5));
    }

    #[test]
    fn a_file_that_is_not_there_has_no_waveform() {
        let waveforms = Waveforms::default();
        let missing = Path::new("/gibt/es/nicht.mkv");
        assert_eq!(
            waveforms.get(Path::new("mpv"), missing, 1),
            WaveformState::Pending
        );
        let mut state = WaveformState::Pending;
        for _ in 0..100 {
            state = waveforms.get(Path::new("mpv"), missing, 1);
            if state != WaveformState::Pending {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(state, WaveformState::None);
    }

    #[test]
    fn states_are_sent_with_a_status() {
        let ready = WaveformState::Ready {
            bucket_ms: BUCKET_MS,
            peaks: "AP8=".into(),
        };
        assert_eq!(
            serde_json::to_value(ready).unwrap(),
            serde_json::json!({ "status": "ready", "bucketMs": 25, "peaks": "AP8=" })
        );
        assert_eq!(
            serde_json::to_value(WaveformState::Pending).unwrap(),
            serde_json::json!({ "status": "pending" })
        );
    }
}
