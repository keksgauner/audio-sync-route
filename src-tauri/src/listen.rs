//! Sound for browsers that listen in on the remote control.
//!
//! A phone that has the remote control open can play what an output plays.
//! For that mpv writes the output's audio track once into a WAV file (stereo,
//! 48 kHz), which the remote control hands out in parts as the browser asks
//! for them. The browser keeps it in step with the app's clock itself.
//!
//! The files are large, about 700 MB an hour. They belong to the session:
//! the folder is emptied when the app starts, and only a few are kept.

use std::collections::HashMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Instant;

use serde::Serialize;

use crate::waveform::{Sound, decode, track_key};

/// Files kept at a time; the one asked for longest ago goes first.
const MAX_FILES: usize = 3;

/// What a browser plays well and every mpv can write.
const LISTEN_SOUND: Sound = Sound {
    wave_header: true,
    format: "s16",
    channels: "stereo",
    rate: 48_000,
};

/// What a browser gets when it asks for the sound of an output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum ListenState {
    /// There is none: listening is not allowed, a stream, nothing loaded, or
    /// the file could not be read.
    None,
    /// The file is being written; ask again.
    Pending,
    /// `file` is the name to fetch below `/api/listen/`.
    Ready { file: String },
}

enum Progress {
    Pending,
    Ready,
    Failed,
}

struct Entry {
    progress: Progress,
    asked: Instant,
}

struct Shared {
    /// By file name.
    entries: Mutex<HashMap<String, Entry>>,
    dir: Mutex<Option<PathBuf>>,
    /// Held while one file is written, so that only one is at a time.
    turn: Mutex<()>,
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
            turn: Mutex::new(()),
            stop: AtomicBool::new(false),
        }))
    }
}

/// `16 hex digits.wav`: nothing else is ever written or handed out, so a
/// name from a request cannot point anywhere else.
fn is_file_name(name: &str) -> bool {
    name.strip_suffix(".wav").is_some_and(|key| {
        key.len() == 16
            && key
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

impl Listening {
    /// Where the files are written. What an earlier session left there is removed.
    pub fn set_dir(&self, dir: PathBuf) {
        if let Ok(old) = fs::read_dir(&dir) {
            for file in old.flatten() {
                let _ = fs::remove_file(file.path());
            }
        }
        *lock(&self.0.dir) = Some(dir);
    }

    /// The sound of `track` in the file at `path`. The first call starts the
    /// work and says `Pending`; `mpv` is the player that decodes.
    pub fn get(&self, mpv: &Path, path: &Path, track: i64) -> ListenState {
        let Some(dir) = lock(&self.0.dir).clone() else {
            return ListenState::None;
        };
        let Some(key) = track_key(path, track) else {
            return ListenState::None;
        };
        let name = format!("{key}.wav");
        let mut entries = lock(&self.0.entries);
        if let Some(entry) = entries.get_mut(&name) {
            entry.asked = Instant::now();
            return match entry.progress {
                Progress::Pending => ListenState::Pending,
                Progress::Ready => ListenState::Ready { file: name },
                Progress::Failed => ListenState::None,
            };
        }
        entries.insert(
            name.clone(),
            Entry {
                progress: Progress::Pending,
                asked: Instant::now(),
            },
        );
        drop(entries);

        let shared = Arc::clone(&self.0);
        let (mpv, path) = (mpv.to_path_buf(), path.to_path_buf());
        let asked_for = name.clone();
        let started = thread::Builder::new()
            .name("listen".to_string())
            .spawn(move || {
                let name = asked_for;
                let written = write(&shared, &mpv, &path, track, &dir, &name);
                let mut entries = lock(&shared.entries);
                if let Some(entry) = entries.get_mut(&name) {
                    entry.progress = if written {
                        Progress::Ready
                    } else {
                        Progress::Failed
                    };
                }
                forget_oldest(&mut entries, &dir);
            });
        if started.is_err() {
            lock(&self.0.entries).remove(&name);
            return ListenState::None;
        }
        ListenState::Pending
    }

    /// Opens a finished file by the name `get` gave.
    pub fn open(&self, name: &str) -> Option<File> {
        if !is_file_name(name) {
            return None;
        }
        let dir = lock(&self.0.dir).clone()?;
        let mut entries = lock(&self.0.entries);
        let entry = entries.get_mut(name)?;
        if !matches!(entry.progress, Progress::Ready) {
            return None;
        }
        entry.asked = Instant::now();
        File::open(dir.join(name)).ok()
    }

    /// Ends the work in progress; its mpv must not outlive the app.
    pub fn stop(&self) {
        self.0.stop.store(true, Ordering::Relaxed);
    }
}

/// Writes under another name first, so that a half-written file is never handed out.
fn write(shared: &Shared, mpv: &Path, path: &Path, track: i64, dir: &Path, name: &str) -> bool {
    let _turn = lock(&shared.turn);
    if shared.stop.load(Ordering::Relaxed) || fs::create_dir_all(dir).is_err() {
        return false;
    }
    let part = dir.join(format!("{name}.part"));
    let done = decode(&shared.stop, mpv, path, track, &part, &LISTEN_SOUND).is_some()
        && fs::rename(&part, dir.join(name)).is_ok();
    if !done {
        let _ = fs::remove_file(&part);
    }
    done
}

/// Keeps the files few: of the finished ones, those asked for longest ago go.
/// Failed ones are forgotten too, so that a later try starts afresh.
fn forget_oldest(entries: &mut HashMap<String, Entry>, dir: &Path) {
    entries.retain(|_, entry| !matches!(entry.progress, Progress::Failed));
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
        for (name, progress, age) in [
            ("a.wav", Progress::Ready, 50),
            ("b.wav", Progress::Ready, 10),
            ("c.wav", Progress::Ready, 40),
            ("d.wav", Progress::Ready, 20),
            ("e.wav", Progress::Ready, 30),
            ("f.wav", Progress::Pending, 99),
            ("g.wav", Progress::Failed, 1),
        ] {
            fs::write(dir.join(name), b"x").unwrap();
            entries.insert(name.to_string(), entry(progress, age));
        }
        forget_oldest(&mut entries, &dir);
        let mut kept: Vec<_> = entries.keys().cloned().collect();
        kept.sort();
        // The three asked for last stay, and what is still being written.
        assert_eq!(kept, ["b.wav", "d.wav", "e.wav", "f.wav"]);
        assert!(!dir.join("a.wav").exists() && !dir.join("c.wav").exists());
        assert!(dir.join("b.wav").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn without_a_folder_or_a_file_there_is_nothing_to_listen_to() {
        let listening = Listening::default();
        let mpv = Path::new("mpv");
        assert_eq!(
            listening.get(mpv, Path::new("/gibt/es/nicht.mkv"), 1),
            ListenState::None
        );
        listening.set_dir(std::env::temp_dir().join("audio-sync-route-listen-none"));
        assert_eq!(
            listening.get(mpv, Path::new("/gibt/es/nicht.mkv"), 1),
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
