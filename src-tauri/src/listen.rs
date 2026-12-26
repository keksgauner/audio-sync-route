//! Sound for browsers that listen in on the remote control.
//!
//! A phone that has the remote control open can play what an output plays.
//! For that mpv writes the output's audio track once into a WAV file (stereo,
//! 48 kHz), which the remote control hands out in parts as the browser asks
//! for them. The browser keeps it in step with the app's clock itself.
//!
//! A stream that has an end is fetched the same way, and its picture as well
//! (with yt-dlp), because a browser cannot open most streams itself.
//!
//! Nobody waits for the whole file: how long it will be is known from the
//! length of the film, so it is handed out from the first second on while the
//! rest is still being written (see `growing`).
//!
//! The files are large, about 700 MB an hour. They belong to the session:
//! the folder is emptied when the app starts, and only a few are kept.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::growing::{self, Content, Growth};
use crate::log;
use crate::source::Source;
use crate::waveform::{Input, Sound, decode, run, stream_key, track_key};

/// Files kept at a time, one for each output there can be; the one asked for longest ago goes first.
const MAX_FILES: usize = 8;
/// A stream nobody asks for any more is not fetched to the end. Generous,
/// because browsers slow down the timers of pages in the background.
const STREAM_PATIENCE: Duration = Duration::from_secs(90);
/// What failed is not tried again before this; a browser asks every second.
const RETRY_AFTER: Duration = Duration::from_secs(10);
/// The ending of the folder a file is written in until it is complete.
const WORK_ENDING: &str = "work";

/// The picture is silent and for a page in a browser: what every browser
/// decodes comes first, and not larger than needed.
const PICTURE_FORMATS: &str = "bv[vcodec^=avc1][ext=mp4][height<=?720]\
/b[vcodec^=avc1][ext=mp4][height<=?720]\
/bv[ext=webm][height<=?720]\
/b[ext=mp4][height<=?720]/b[ext=webm][height<=?720]/bv/b";

/// What a browser plays well and every mpv can write.
const LISTEN_SOUND: Sound = Sound {
    // The app puts one in front itself: mpv only knows the length at the end.
    wave_header: false,
    format: "s16",
    channels: "stereo",
    rate: 48_000,
};

/// Bytes of one second of it.
const BYTES_PER_SECOND: u64 = 48_000 * 2 * 2;

/// Bytes of raw sound for `seconds`, always whole samples. No more than a WAV
/// file can hold, which is six hours.
fn sound_bytes(seconds: f64) -> u64 {
    let samples = (seconds.max(0.0) * 48_000.0).ceil() as u64;
    (samples * 4).min(u64::from(u32::MAX) - 64)
}

/// The start of a WAV file with `length` bytes of sound.
fn wave_head(length: u64) -> Vec<u8> {
    let length = u32::try_from(length).unwrap_or(u32::MAX - 64);
    let mut head = Vec::with_capacity(44);
    head.extend_from_slice(b"RIFF");
    head.extend_from_slice(&(length + 36).to_le_bytes());
    head.extend_from_slice(b"WAVEfmt ");
    head.extend_from_slice(&16_u32.to_le_bytes());
    // Plain samples, two channels.
    head.extend_from_slice(&1_u16.to_le_bytes());
    head.extend_from_slice(&2_u16.to_le_bytes());
    head.extend_from_slice(&48_000_u32.to_le_bytes());
    head.extend_from_slice(&(BYTES_PER_SECOND as u32).to_le_bytes());
    head.extend_from_slice(&4_u16.to_le_bytes());
    head.extend_from_slice(&16_u16.to_le_bytes());
    head.extend_from_slice(b"data");
    head.extend_from_slice(&length.to_le_bytes());
    head
}

/// What a browser gets when it asks for the sound of an output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum ListenState {
    /// There is none: listening is not allowed, a live stream, nothing loaded,
    /// or the source could not be read.
    None,
    /// Nothing of the file is there yet; ask again.
    Pending,
    /// `file` is the name to fetch below `/api/listen/`. The end of it may
    /// still be on its way; whoever asks for that waits.
    Ready { file: String },
}

enum Progress {
    Pending,
    Ready,
    Failed,
}

struct Entry {
    progress: Progress,
    /// When it was last asked for, or when it failed.
    asked: Instant,
    growth: Growth,
    /// Bytes of raw sound there will be; `None` for a picture, which is only
    /// handed out whole.
    total: Option<u64>,
}

struct Shared {
    /// By file name.
    entries: Mutex<HashMap<String, Entry>>,
    dir: Mutex<Option<PathBuf>>,
    /// How many files are being written right now.
    writing: Mutex<usize>,
    stop: AtomicBool,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Writes the files in the background and knows which are there.
#[derive(Clone)]
pub struct Listening(Arc<Shared>);

impl Default for Listening {
    fn default() -> Self {
        Self(Arc::new(Shared {
            entries: Mutex::new(HashMap::new()),
            dir: Mutex::new(None),
            writing: Mutex::new(0),
            stop: AtomicBool::new(false),
        }))
    }
}

/// `16 hex digits.wav`, or `.mp4` for a picture: nothing else is ever written or handed out, so a
/// name from a request cannot point anywhere else.
fn is_file_name(name: &str) -> bool {
    let key = name
        .strip_suffix(".wav")
        .or_else(|| name.strip_suffix(PICTURE_ENDING));
    key.is_some_and(|key| {
        key.len() == 16
            && key
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

/// What a stream's picture is kept as, whatever is inside.
const PICTURE_ENDING: &str = ".mp4";

/// The type a browser is told for a picture that was fetched, by how the file
/// begins. `None` for what no browser shows.
pub(crate) fn fetched_type(file: &mut File) -> Option<&'static str> {
    let mut start = [0_u8; 8];
    file.read_exact(&mut start).ok()?;
    file.rewind().ok()?;
    if &start[4..] == b"ftyp" {
        Some("video/mp4")
    } else if start[..4] == [0x1a, 0x45, 0xdf, 0xa3] {
        Some("video/webm")
    } else {
        None
    }
}

/// Lets yt-dlp fetch the picture of the page or stream at `url` into `to`.
fn fetch_picture(stopped: &dyn Fn() -> bool, ytdl: &Path, url: &str, to: &Path) -> bool {
    let mut command = Command::new(ytdl);
    command.args(crate::ytdl::arguments_for(ytdl));
    command
        // The user's own settings could put the file elsewhere.
        .args(["--ignore-config", "--quiet", "--no-part", "--no-mtime"])
        .args(["--no-playlist", "--playlist-items", "1"])
        // It would never end.
        .args(["--match-filters", "!is_live"])
        .args(["--socket-timeout", "15", "--format", PICTURE_FORMATS])
        .arg("--output")
        // `%` begins a field of yt-dlp's file name patterns.
        .arg(to.display().to_string().replace('%', "%%"))
        .arg("--")
        .arg(url);
    run(command, stopped).is_some()
        && File::open(to).is_ok_and(|mut file| fetched_type(&mut file).is_some())
}

impl Listening {
    /// Where the files are written. What an earlier session left there is removed.
    pub fn set_dir(&self, dir: PathBuf) {
        if let Ok(old) = fs::read_dir(&dir) {
            for file in old.flatten() {
                let path = file.path();
                if path.extension().is_some_and(|ending| ending == WORK_ENDING) {
                    let _ = fs::remove_dir_all(path);
                } else {
                    let _ = fs::remove_file(path);
                }
            }
        }
        *lock(&self.0.dir) = Some(dir);
    }

    /// The sound of `track` in the file at `path`. The first call starts the
    /// work and says `Pending`; `mpv` is the player that decodes.
    /// `seconds` is how long it is.
    pub fn get(&self, mpv: &Path, path: &Path, track: i64, seconds: f64) -> ListenState {
        let Some(key) = track_key(path, track) else {
            return ListenState::None;
        };
        let (mpv, input) = (mpv.to_path_buf(), Input::of(&Source::file(path), None));
        let total = Some(sound_bytes(seconds));
        self.obtain(format!("{key}.wav"), None, total, move |stopped, to| {
            decode(stopped, &mpv, &input, track, to, &LISTEN_SOUND).is_some()
        })
    }

    /// The sound of a video that is being fetched: `track` in what mpv finds
    /// at `location`. `name` stands for the video and the track.
    pub fn get_download(
        &self,
        mpv: &Path,
        location: String,
        track: i64,
        name: &str,
        seconds: f64,
    ) -> ListenState {
        let mpv = mpv.to_path_buf();
        let input = Input::fetched(location);
        let total = Some(sound_bytes(seconds));
        self.obtain(format!("{name}.wav"), None, total, move |stopped, to| {
            decode(stopped, &mpv, &input, track, to, &LISTEN_SOUND).is_some()
        })
    }

    /// The sound of `track` in the stream at `url`, which must have an end.
    /// `ytdl` is the yt-dlp to use, else the one mpv finds.
    pub fn get_stream(
        &self,
        mpv: &Path,
        ytdl: Option<PathBuf>,
        url: &str,
        track: i64,
        seconds: f64,
    ) -> ListenState {
        let key = stream_key(url, track);
        let (mpv, source) = (mpv.to_path_buf(), Source::Stream(url.to_string()));
        self.obtain(
            format!("{key}.wav"),
            Some(STREAM_PATIENCE),
            Some(sound_bytes(seconds)),
            move |stopped, to| {
                let input = Input::of(&source, ytdl.as_deref());
                decode(stopped, &mpv, &input, track, to, &LISTEN_SOUND).is_some()
            },
        )
    }

    /// The picture of the page or stream at `url`, which must have an end.
    pub fn get_picture(&self, ytdl: Option<PathBuf>, url: &str) -> ListenState {
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return ListenState::None;
        }
        // No track has this number, so the key is one of its own.
        let key = stream_key(url, -1);
        let ytdl = ytdl.unwrap_or_else(|| PathBuf::from("yt-dlp"));
        let url = url.to_string();
        self.obtain(
            format!("{key}{PICTURE_ENDING}"),
            Some(STREAM_PATIENCE),
            None,
            move |stopped, to| fetch_picture(stopped, &ytdl, &url, to),
        )
    }

    /// Opens a finished picture by the name `get_picture` gave, with its type.
    pub fn open_picture(&self, name: &str) -> Option<(Content, &'static str)> {
        let mut file = self.open_file(name)?.0;
        let kind = fetched_type(&mut file)?;
        Some((Content::whole(file).ok()?, kind))
    }

    /// The file `name`, or how far it is. If it is not there, `work` writes it
    /// in the background; with `total` it is ready as soon as its first second
    /// is there. With `patience` it is told to stop once nobody has
    /// asked for the file for that long.
    fn obtain(
        &self,
        name: String,
        patience: Option<Duration>,
        total: Option<u64>,
        work: impl FnOnce(&dyn Fn() -> bool, &Path) -> bool + Send + 'static,
    ) -> ListenState {
        let Some(dir) = lock(&self.0.dir).clone() else {
            return ListenState::None;
        };
        let mut entries = lock(&self.0.entries);
        forget_failed(&mut entries);
        if let Some(entry) = entries.get_mut(&name) {
            let state = match entry.progress {
                Progress::Pending if has_begun(&dir, &name, entry.total) => {
                    ListenState::Ready { file: name }
                }
                Progress::Pending => ListenState::Pending,
                Progress::Ready => ListenState::Ready { file: name },
                Progress::Failed => return ListenState::None,
            };
            entry.asked = Instant::now();
            return state;
        }
        let growth = Growth::default();
        entries.insert(
            name.clone(),
            Entry {
                progress: Progress::Pending,
                asked: Instant::now(),
                growth: growth.clone(),
                total,
            },
        );
        drop(entries);

        let shared = Arc::clone(&self.0);
        let asked_for = name.clone();
        let started = thread::Builder::new()
            .name("listen".to_string())
            .spawn(move || {
                let name = asked_for;
                let work_file = work_folder(&dir, &name).join(&name);
                let stopped = || {
                    // Longer than announced: a stream that has no end after all.
                    let endless = total.is_some_and(|total| {
                        growing::length(&work_file) > total + 60 * BYTES_PER_SECOND
                    });
                    // Once a browser has the start it does not ask again.
                    let begun = has_begun(&dir, &name, total);
                    shared.stop.load(Ordering::Relaxed)
                        || endless
                        || !begun
                            && patience.is_some_and(|patience| {
                                lock(&shared.entries)
                                    .get(&name)
                                    .is_none_or(|entry| entry.asked.elapsed() > patience)
                            })
                };
                let written = write(&shared, &stopped, &dir, &name, work);
                growth.finish(written);
                let mut entries = lock(&shared.entries);
                let given_up = !written
                    && patience.is_some_and(|patience| {
                        entries
                            .get(&name)
                            .is_some_and(|entry| entry.asked.elapsed() > patience)
                    });
                if given_up {
                    // Not a failure: whoever asks again gets it from the start.
                    entries.remove(&name);
                } else if let Some(entry) = entries.get_mut(&name) {
                    if written {
                        entry.progress = Progress::Ready;
                    } else {
                        log::error("listen", format!("{name} could not be written"));
                        entry.progress = Progress::Failed;
                        entry.asked = Instant::now();
                    }
                }
                forget_oldest(&mut entries, &dir);
            });
        if started.is_err() {
            lock(&self.0.entries).remove(&name);
            return ListenState::None;
        }
        ListenState::Pending
    }

    /// Opens a sound by the name `get` gave.
    pub fn open(&self, name: &str) -> Option<Content> {
        let (file, growth, total) = self.open_file(name)?;
        let total = total?;
        Some(Content::sound(file, growth, wave_head(total), total))
    }

    fn open_file(&self, name: &str) -> Option<(File, Growth, Option<u64>)> {
        if !is_file_name(name) {
            return None;
        }
        let dir = lock(&self.0.dir).clone()?;
        let mut entries = lock(&self.0.entries);
        let entry = entries.get_mut(name)?;
        let file = match entry.progress {
            Progress::Ready => File::open(dir.join(name)).ok()?,
            Progress::Pending if entry.total.is_some() => {
                File::open(work_folder(&dir, name).join(name))
                    // Finished between the two looks.
                    .or_else(|_| File::open(dir.join(name)))
                    .ok()?
            }
            _ => return None,
        };
        entry.asked = Instant::now();
        Some((file, entry.growth.clone(), entry.total))
    }

    /// Ends the work in progress; its mpv must not outlive the app.
    pub fn stop(&self) {
        self.0.stop.store(true, Ordering::Relaxed);
    }
}

/// Files written at the same time. More would slow down the playback, fewer
/// would let a second language wait for the first to be through.
const MAX_WRITING: usize = 3;

/// The right to write one file, until dropped.
struct Turn<'a>(&'a Mutex<usize>);

impl<'a> Turn<'a> {
    fn take(writing: &'a Mutex<usize>, stopped: &dyn Fn() -> bool) -> Option<Self> {
        loop {
            if stopped() {
                return None;
            }
            {
                let mut count = lock(writing);
                if *count < MAX_WRITING {
                    *count += 1;
                    return Some(Self(writing));
                }
            }
            thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        *lock(self.0) -= 1;
    }
}

/// Where a file is written until it is whole.
fn work_folder(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.{WORK_ENDING}"))
}

/// Whether there is enough of a sound of `total` bytes to begin with it.
fn has_begun(dir: &Path, name: &str, total: Option<u64>) -> bool {
    total.is_some_and(|total| {
        growing::length(&work_folder(dir, name).join(name)) >= BYTES_PER_SECOND.min(total).max(1)
    })
}

/// Lets `work` write in a folder of its own first, so that a half-written file
/// is never handed out and nothing else it leaves behind stays.
fn write(
    shared: &Shared,
    stopped: &dyn Fn() -> bool,
    dir: &Path,
    name: &str,
    work: impl FnOnce(&dyn Fn() -> bool, &Path) -> bool,
) -> bool {
    let Some(_turn) = Turn::take(&shared.writing, stopped) else {
        return false;
    };
    let folder = work_folder(dir, name);
    if stopped() || fs::create_dir_all(&folder).is_err() {
        return false;
    }
    let part = folder.join(name);
    let done = work(stopped, &part) && fs::rename(&part, dir.join(name)).is_ok();
    let _ = fs::remove_dir_all(&folder);
    done
}

/// What failed a while ago may be tried afresh.
fn forget_failed(entries: &mut HashMap<String, Entry>) {
    entries.retain(|_, entry| {
        !matches!(entry.progress, Progress::Failed) || entry.asked.elapsed() < RETRY_AFTER
    });
}

/// Keeps the files few: of the finished ones, those asked for longest ago go.
fn forget_oldest(entries: &mut HashMap<String, Entry>, dir: &Path) {
    loop {
        let ready = entries
            .iter()
            .filter(|(_, entry)| matches!(entry.progress, Progress::Ready));
        if ready.clone().count() <= MAX_FILES {
            return;
        }
        let Some(oldest) = ready
            .min_by_key(|(_, entry)| entry.asked)
            .map(|(name, _)| name.clone())
        else {
            return;
        };
        entries.remove(&oldest);
        let _ = fs::remove_file(dir.join(oldest));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn only_names_of_our_own_files_are_accepted() {
        assert!(is_file_name("0123456789abcdef.wav"));
        assert!(is_file_name("0123456789abcdef.mp4"));
        assert!(!is_file_name("0123456789abcdef"));
        assert!(!is_file_name("0123456789ABCDEF.wav"));
        assert!(!is_file_name("0123456789abcde.wav"));
        assert!(!is_file_name("../../etc/passwd.wav"));
        assert!(!is_file_name("0123456789abcdef.wav.part"));
        assert!(!is_file_name(""));
    }

    fn entry(progress: Progress, age: u64) -> Entry {
        Entry {
            progress,
            asked: Instant::now() - Duration::from_secs(age),
            growth: Growth::default(),
            total: None,
        }
    }

    #[test]
    fn the_files_asked_for_longest_ago_are_removed_first() {
        let dir = std::env::temp_dir().join(format!(
            "audio-sync-route-listen-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut entries = HashMap::new();
        // Two more than are kept, from the newest to the oldest.
        for age in 0..MAX_FILES as u64 + 2 {
            let name = format!("{age}.wav");
            fs::write(dir.join(&name), b"x").unwrap();
            entries.insert(name, entry(Progress::Ready, age));
        }
        entries.insert("new.wav".to_string(), entry(Progress::Pending, 99));
        forget_oldest(&mut entries, &dir);
        // Those asked for last stay, and what is still being written.
        assert_eq!(entries.len(), MAX_FILES + 1);
        assert!(entries.contains_key("new.wav"));
        for (age, there) in [(0, true), (MAX_FILES - 1, true), (MAX_FILES, false)] {
            assert_eq!(dir.join(format!("{age}.wav")).exists(), there, "{age}");
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn what_failed_is_tried_again_only_after_a_while() {
        let mut entries = HashMap::from([
            ("a.wav".to_string(), entry(Progress::Failed, 1)),
            (
                "b.wav".to_string(),
                entry(Progress::Failed, RETRY_AFTER.as_secs() + 1),
            ),
            ("c.wav".to_string(), entry(Progress::Pending, 999)),
        ]);
        forget_failed(&mut entries);
        let mut kept: Vec<_> = entries.keys().cloned().collect();
        kept.sort();
        assert_eq!(kept, ["a.wav", "c.wav"]);
    }

    fn settled(ask: impl Fn() -> ListenState) -> ListenState {
        for _ in 0..200 {
            let state = ask();
            if state != ListenState::Pending {
                return state;
            }
            thread::sleep(Duration::from_millis(10));
        }
        ListenState::Pending
    }

    #[test]
    fn a_picture_is_handed_out_with_its_type_and_leaves_nothing_else() {
        let dir = std::env::temp_dir().join(format!(
            "audio-sync-route-picture-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let listening = Listening::default();
        listening.set_dir(dir.clone());
        let name = "0123456789abcdef.mp4";
        let ask = || {
            listening.obtain(name.to_string(), None, None, |_, to| {
                fs::write(to, b"\0\0\0\x18ftypmp42").is_ok()
                    && fs::write(to.with_extension("frag"), b"x").is_ok()
            })
        };
        assert_eq!(
            settled(ask),
            ListenState::Ready {
                file: name.to_string()
            }
        );
        let (_, kind) = listening.open_picture(name).unwrap();
        assert_eq!(kind, "video/mp4");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_sound_is_handed_out_while_it_is_written() {
        let dir =
            std::env::temp_dir().join(format!("audio-sync-route-early-{}", std::process::id()));
        let listening = Listening::default();
        listening.set_dir(dir.clone());
        let name = "0123456789abcdef.wav";
        let (go_on, wait) = std::sync::mpsc::channel::<()>();
        let wait = Mutex::new(Some(wait));
        let ask = || {
            let wait = lock(&wait).take();
            let total = Some(sound_bytes(2.0));
            listening.obtain(name.to_string(), None, total, move |_, to| {
                let second = vec![7; BYTES_PER_SECOND as usize];
                fs::write(to, &second).unwrap();
                wait.unwrap().recv().unwrap();
                fs::write(to, [&second[..], &second[..]].concat()).is_ok()
            })
        };
        let file = name.to_string();
        assert_eq!(settled(ask), ListenState::Ready { file });
        let content = listening.open(name).unwrap();
        assert_eq!(content.total(), 44 + 2 * BYTES_PER_SECOND);
        let mut reader = content.read_from(0);
        let mut first = vec![0; 1000];
        reader.read_exact(&mut first).unwrap();
        assert_eq!((&first[..4], first[44]), (&b"RIFF"[..], 7));
        // The rest arrives once it is written, and also after the file moved.
        go_on.send(()).unwrap();
        let mut rest = Vec::new();
        reader.read_to_end(&mut rest).unwrap();
        assert_eq!(rest.len() as u64, 44 + 2 * BYTES_PER_SECOND - 1000);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_stream_nobody_asks_for_is_given_up_and_can_be_asked_for_again() {
        let dir = std::env::temp_dir().join(format!(
            "audio-sync-route-patience-test-{}",
            std::process::id()
        ));
        let listening = Listening::default();
        listening.set_dir(dir.clone());
        let name = "0123456789abcdef.wav";
        let endless = |stopped: &dyn Fn() -> bool, _: &Path| {
            while !stopped() {
                thread::sleep(Duration::from_millis(5));
            }
            false
        };
        let patience = Some(Duration::from_millis(50));
        assert_eq!(
            listening.obtain(name.to_string(), patience, None, endless),
            ListenState::Pending
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        while !lock(&listening.0.entries).is_empty() {
            assert!(Instant::now() < deadline, "it was not given up");
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            listening.obtain(name.to_string(), None, None, |_, _| false),
            ListenState::Pending
        );
        listening.stop();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_web_addresses_have_a_picture_to_fetch() {
        let listening = Listening::default();
        listening.set_dir(std::env::temp_dir().join("audio-sync-route-listen-none"));
        assert_eq!(
            listening.get_picture(None, "rtsp://camera.local/1"),
            ListenState::None
        );
    }

    #[test]
    fn without_a_folder_or_a_file_there_is_nothing_to_listen_to() {
        let listening = Listening::default();
        let mpv = Path::new("mpv");
        assert_eq!(
            listening.get(mpv, Path::new("/gibt/es/nicht.mkv"), 1, 9.0),
            ListenState::None
        );
        listening.set_dir(std::env::temp_dir().join("audio-sync-route-listen-none"));
        assert_eq!(
            listening.get(mpv, Path::new("/gibt/es/nicht.mkv"), 1, 9.0),
            ListenState::None
        );
        assert!(listening.open("0123456789abcdef.wav").is_none());
        assert!(listening.open("../settings.json").is_none());
    }

    #[test]
    fn states_are_sent_with_a_status() {
        assert_eq!(
            serde_json::to_value(ListenState::Ready {
                file: "0123456789abcdef.wav".to_string()
            })
            .unwrap(),
            serde_json::json!({ "status": "ready", "file": "0123456789abcdef.wav" })
        );
        assert_eq!(
            serde_json::to_value(ListenState::Pending).unwrap(),
            serde_json::json!({ "status": "pending" })
        );
    }
}
