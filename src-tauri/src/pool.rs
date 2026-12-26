//! What there is to play: every file and address once, with its audio tracks,
//! whichever outputs use it.
//!
//! What is added is looked at in the background, so that its tracks are known
//! before an output plays it. Whatever an output opens some other way turns
//! up here as well. Files a browser sends are kept in a folder of the app
//! until they are removed from the pool.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::downloads::Download;
use crate::error::{AppError, Result};
use crate::files::is_media;
use crate::lang::Lang;
use crate::log;
use crate::mpv::protocol::{AudioTrack, PictureFormat};
use crate::source::Source;

/// More entries than this are refused.
pub const MAX_ITEMS: usize = 200;
/// An entry plays louder or quieter by at most this many dB.
pub const MAX_GAIN: f64 = 24.0;
/// Ending the app waits this long for what is being looked at.
const END_PATIENCE: Duration = Duration::from_secs(1);
/// Ending of a file that is still being sent.
const PARTIAL: &str = "part";
/// Longest name a sent file keeps, in bytes; file systems allow 255.
const MAX_NAME: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PoolStatus {
    /// Its tracks are not known yet.
    Loading,
    Ready,
    Failed,
}

/// An entry as the interface sees it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PoolItem {
    pub id: u32,
    /// The file's path or the stream's address.
    pub path: String,
    /// A short name for display.
    pub file_name: String,
    pub is_stream: bool,
    /// Sent by a browser: the app's own copy, deleted with the entry.
    pub uploaded: bool,
    pub status: PoolStatus,
    /// Why it cannot be played, or with `Ready` why it broke off while it played.
    pub error: Option<String>,
    pub tracks: Vec<AudioTrack>,
    /// Seconds; `None` as long as it is not known, and for what is live.
    pub duration: Option<f64>,
    /// A radio or a live stream, without an end.
    pub live: bool,
    pub has_video: bool,
    /// Percent of the video the app has fetched, 100 once it is whole; `None`
    /// for what is not fetched.
    pub fetched: Option<u8>,
    /// Size of the picture and the like, as far as the file tells.
    pub picture: Option<PictureFormat>,
    /// Bytes of the file, or of the video the app fetches.
    pub file_size: Option<u64>,
    /// Where playing begins and ends, in seconds, if the entry is cut.
    pub clip_start: Option<f64>,
    pub clip_end: Option<f64>,
    /// How much louder it plays than it is, in dB; negative is quieter.
    pub gain: f64,
}

/// What is known of a source once it was opened.
#[derive(Debug, Clone, Default)]
pub struct Contents {
    pub tracks: Vec<AudioTrack>,
    pub duration: f64,
    /// It has no end; `duration` is only what mpv had of it when it was opened.
    pub live: bool,
    pub has_video: bool,
    pub picture: Option<PictureFormat>,
    /// Bytes, for what is not fetched.
    pub file_size: Option<u64>,
    /// The video behind an address. Held here, it stays in the cache.
    pub video: Option<Arc<Download>>,
}

#[derive(Debug)]
enum Progress {
    Loading,
    Ready(Contents),
    /// The message in German and English.
    Failed([String; 2]),
}

#[derive(Debug)]
struct Entry {
    id: u32,
    source: Source,
    /// Where playing begins and ends, if the user cut it.
    clip: (Option<f64>, Option<f64>),
    uploaded: bool,
    progress: Progress,
    /// Why it broke off after it was ready, in German and English.
    broken: Option<[String; 2]>,
}

#[derive(Default)]
struct Shared {
    entries: Mutex<Vec<Entry>>,
    /// In dB, by source: known before an entry is there when a setup is loaded.
    /// Locked after `entries` where both are needed.
    gains: Mutex<HashMap<String, f64>>,
    next: AtomicUsize,
    upload_dir: Mutex<Option<PathBuf>>,
    stop: AtomicBool,
    /// Sources being looked at right now.
    running: AtomicUsize,
}

#[derive(Clone, Default)]
pub struct Pool(Arc<Shared>);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Looks into a source; the closure says when to give up.
pub type Look = Arc<dyn Fn(&Source, &dyn Fn() -> bool) -> Result<Contents> + Send + Sync>;

impl Pool {
    /// `fetched` tells how much of a stream is on this machine, by its address.
    pub fn state(&self, lang: Lang, fetched: impl Fn(&str) -> Option<u8>) -> Vec<PoolItem> {
        lock(&self.0.entries)
            .iter()
            .map(|entry| {
                let contents = match &entry.progress {
                    Progress::Ready(contents) => Some(contents),
                    _ => None,
                };
                PoolItem {
                    id: entry.id,
                    path: entry.source.text(),
                    file_name: contents
                        .and_then(|contents| contents.video.as_ref()?.title.clone())
                        .unwrap_or_else(|| entry.source.name()),
                    is_stream: entry.source.is_stream(),
                    uploaded: entry.uploaded,
                    status: match entry.progress {
                        Progress::Loading => PoolStatus::Loading,
                        Progress::Ready(_) => PoolStatus::Ready,
                        Progress::Failed(_) => PoolStatus::Failed,
                    },
                    error: match &entry.progress {
                        Progress::Failed(why) => Some(why),
                        _ => entry.broken.as_ref(),
                    }
                    .map(|[de, en]| lang.pick(de, en).to_string()),
                    tracks: contents.map_or_else(Vec::new, |contents| contents.tracks.clone()),
                    duration: contents
                        .filter(|contents| !contents.live)
                        .map(|contents| contents.duration),
                    live: contents.is_some_and(|contents| contents.live),
                    has_video: contents.is_some_and(|contents| contents.has_video),
                    picture: contents.and_then(|contents| contents.picture.clone()),
                    file_size: contents.and_then(|contents| match &contents.video {
                        Some(video) => video.size(),
                        None => contents.file_size,
                    }),
                    fetched: match &entry.source {
                        Source::Stream(url) => fetched(url),
                        Source::File(_) => None,
                    },
                    clip_start: entry.clip.0,
                    clip_end: entry.clip.1,
                    gain: self.gain_of(&entry.source),
                }
            })
            .collect()
    }

    /// Adds sources and has `look` find out what is in them. One that is here
    /// already is not added again; if it had failed it gets another try.
    pub fn add(&self, sources: Vec<Source>, look: &Look) -> Result<()> {
        self.insert(sources, false, look)
    }

    fn insert(&self, sources: Vec<Source>, uploaded: bool, look: &Look) -> Result<()> {
        let (mut files, mut streams) = (Vec::new(), Vec::new());
        // What found its place is looked at, also if not all of it did.
        let mut outcome = Ok(());
        {
            let mut entries = lock(&self.0.entries);
            for source in sources {
                let full = entries.len() >= MAX_ITEMS;
                let known = entries.iter_mut().find(|entry| entry.source == source);
                let id = match known {
                    Some(entry) if matches!(entry.progress, Progress::Failed(_)) => {
                        entry.progress = Progress::Loading;
                        entry.id
                    }
                    Some(_) => continue,
                    None if full => {
                        outcome = Err(AppError::PoolFull(MAX_ITEMS));
                        continue;
                    }
                    None => {
                        let id = self.next_id();
                        entries.push(Entry {
                            clip: (None, None),
                            id,
                            source: source.clone(),
                            uploaded,
                            progress: Progress::Loading,
                            broken: None,
                        });
                        id
                    }
                };
                let queue = if source.is_stream() {
                    &mut streams
                } else {
                    &mut files
                };
                queue.push((id, source));
            }
        }
        // One after the other, but no file waits for a slow address.
        for queue in [files, streams] {
            if queue.is_empty() {
                continue;
            }
            let (pool, look) = (self.clone(), Arc::clone(look));
            thread::Builder::new()
                .name("pool".to_string())
                .spawn(move || {
                    for (id, source) in queue {
                        pool.look_at(id, &source, &look);
                    }
                })
                .map_err(AppError::Spawn)?;
        }
        outcome
    }

    fn next_id(&self) -> u32 {
        // Starts at 1.
        self.0.next.fetch_add(1, Ordering::Relaxed) as u32 + 1
    }

    fn look_at(&self, id: u32, source: &Source, look: &Look) {
        self.0.running.fetch_add(1, Ordering::Relaxed);
        // Also over if an output has opened it meanwhile.
        let stopped = || {
            self.0.stop.load(Ordering::Relaxed)
                || !lock(&self.0.entries)
                    .iter()
                    .any(|entry| entry.id == id && matches!(entry.progress, Progress::Loading))
        };
        if !stopped() {
            let found = look(source, &stopped);
            let mut entries = lock(&self.0.entries);
            let entry = entries
                .iter_mut()
                .find(|entry| entry.id == id && matches!(entry.progress, Progress::Loading));
            match (entry, found) {
                (Some(entry), Ok(contents)) => entry.progress = Progress::Ready(contents),
                (Some(_), Err(AppError::Cancelled)) => entries.retain(|entry| entry.id != id),
                (Some(entry), Err(error)) => {
                    log::error("pool", error.message(Lang::En));
                    entry.progress = Progress::Failed(both(&error));
                }
                (None, _) => {}
            }
        }
        self.0.running.fetch_sub(1, Ordering::Relaxed);
    }

    /// An output has opened `source`, so all of it is known.
    pub fn remember(&self, source: &Source, mut contents: Contents) {
        let mut entries = lock(&self.0.entries);
        // An output that only sounds leaves out the picture's file.
        if contents.has_video
            && contents.picture.is_none()
            && let Some(Progress::Ready(before)) = entries
                .iter()
                .find(|entry| entry.source == *source)
                .map(|entry| &entry.progress)
        {
            contents.picture.clone_from(&before.picture);
        }
        let progress = Progress::Ready(contents);
        if let Some(entry) = entries.iter_mut().find(|entry| entry.source == *source) {
            entry.progress = progress;
            entry.broken = None;
        } else if entries.len() < MAX_ITEMS {
            entries.push(Entry {
                clip: (None, None),
                id: self.next_id(),
                source: source.clone(),
                uploaded: false,
                progress,
                broken: None,
            });
        }
    }

    /// Notes that `source` did not open or broke off, so that it can be tried
    /// again from here. What is known of an entry that was ready stays.
    pub fn fail(&self, source: &Source, error: &AppError) {
        let mut entries = lock(&self.0.entries);
        if let Some(entry) = entries.iter_mut().find(|entry| entry.source == *source) {
            match entry.progress {
                Progress::Ready(_) => entry.broken = Some(both(error)),
                _ => entry.progress = Progress::Failed(both(error)),
            }
        } else if entries.len() < MAX_ITEMS {
            entries.push(Entry {
                clip: (None, None),
                id: self.next_id(),
                source: source.clone(),
                uploaded: false,
                progress: Progress::Failed(both(error)),
                broken: None,
            });
        }
    }

    /// Whether the entry with this source has failed or broken off.
    pub fn has_failed(&self, source: &Source) -> bool {
        lock(&self.0.entries).iter().any(|entry| {
            entry.source == *source
                && (entry.broken.is_some() || matches!(entry.progress, Progress::Failed(_)))
        })
    }

    /// Looks once more into an entry that failed or broke off.
    pub fn retry(&self, id: u32, look: &Look) -> Result<()> {
        let source = {
            let mut entries = lock(&self.0.entries);
            let entry = entries
                .iter_mut()
                .find(|entry| entry.id == id)
                .ok_or(AppError::BadPoolItem)?;
            if entry.broken.take().is_none() && !matches!(entry.progress, Progress::Failed(_)) {
                return Ok(());
            }
            // From here on it is one that failed, which `insert` tries again.
            entry.progress = Progress::Failed(Default::default());
            entry.source.clone()
        };
        self.insert(vec![source], false, look)
    }

    /// The source of an entry that can be played, and its tracks.
    pub fn ready(&self, id: u32) -> Result<(Source, Vec<AudioTrack>)> {
        lock(&self.0.entries)
            .iter()
            .find(|entry| entry.id == id)
            .and_then(|entry| match &entry.progress {
                Progress::Ready(contents) => Some((entry.source.clone(), contents.tracks.clone())),
                _ => None,
            })
            .ok_or(AppError::BadPoolItem)
    }

    /// Notes that a source turned out to have no end.
    pub fn is_live(&self, source: &Source) {
        for entry in lock(&self.0.entries).iter_mut() {
            if entry.source == *source
                && let Progress::Ready(contents) = &mut entry.progress
            {
                contents.live = true;
            }
        }
    }

    /// The source of an entry that can come after another: it must be ready
    /// and have an end, which a radio or a live stream has not.
    pub fn queueable(&self, id: u32) -> Result<Source> {
        lock(&self.0.entries)
            .iter()
            .find(|entry| entry.id == id)
            .ok_or(AppError::BadPoolItem)
            .and_then(|entry| match &entry.progress {
                Progress::Ready(contents) if !contents.live && contents.duration > 0.0 => {
                    Ok(entry.source.clone())
                }
                Progress::Ready(_) => Err(AppError::NoEnd),
                _ => Err(AppError::BadPoolItem),
            })
    }

    /// Cuts an entry: playing begins at `start` and ends at `end`, in
    /// seconds. `None` leaves that side as it is in the source.
    pub fn set_clip(&self, id: u32, start: Option<f64>, end: Option<f64>) -> Result<()> {
        let start = start.filter(|&start| start > 0.0);
        let sound = |time: Option<f64>| time.is_none_or(|time| time.is_finite() && time >= 0.0);
        if !sound(start) || !sound(end) || matches!((start, end), (Some(a), Some(b)) if b <= a) {
            return Err(AppError::BadClip);
        }
        lock(&self.0.entries)
            .iter_mut()
            .find(|entry| entry.id == id)
            .map(|entry| entry.clip = (start, end))
            .ok_or(AppError::BadPoolItem)
    }

    /// Has an entry play louder or quieter by `gain` dB. Gives its source.
    pub fn set_gain(&self, id: u32, gain: f64) -> Result<Source> {
        let source = self.source(id)?;
        self.set_gains([(source.text(), gain)]);
        Ok(source)
    }

    /// The same for sources that need not be in the pool yet.
    pub fn set_gains(&self, wanted: impl IntoIterator<Item = (String, f64)>) {
        let mut gains = lock(&self.0.gains);
        for (source, gain) in wanted {
            let gain = if gain.is_finite() {
                gain.clamp(-MAX_GAIN, MAX_GAIN)
            } else {
                0.0
            };
            if gain == 0.0 {
                gains.remove(&source);
            } else {
                gains.insert(source, gain);
            }
        }
    }

    /// By how many dB this source plays louder than it is.
    pub fn gain_of(&self, source: &Source) -> f64 {
        lock(&self.0.gains)
            .get(&source.text())
            .copied()
            .unwrap_or_default()
    }

    /// Where the entry with this source begins and ends, if it is cut.
    pub fn clip_of(&self, source: &Source) -> (Option<f64>, Option<f64>) {
        lock(&self.0.entries)
            .iter()
            .find(|entry| &entry.source == source)
            .map_or((None, None), |entry| entry.clip)
    }

    /// The source of an entry, whatever is known of it yet.
    pub fn source(&self, id: u32) -> Result<Source> {
        lock(&self.0.entries)
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| entry.source.clone())
            .ok_or(AppError::BadPoolItem)
    }

    /// Whether an entry may be put in the queue. One that is still looked
    /// into may: what it is shows by the time its turn comes.
    pub fn may_queue(&self, id: u32) -> Result<()> {
        lock(&self.0.entries)
            .iter()
            .find(|entry| entry.id == id)
            .ok_or(AppError::BadPoolItem)
            .and_then(|entry| match &entry.progress {
                Progress::Ready(contents) if contents.duration <= 0.0 => Err(AppError::NoEnd),
                Progress::Failed(_) => Err(AppError::BadPoolItem),
                _ => Ok(()),
            })
    }

    /// Takes an entry out, unless `used` says that an output plays it. A file
    /// a browser sent is deleted, all others are left alone.
    pub fn remove(&self, id: u32, used: impl Fn(&Source) -> bool) -> Result<()> {
        let mut entries = lock(&self.0.entries);
        let index = entries
            .iter()
            .position(|entry| entry.id == id)
            .ok_or(AppError::BadPoolItem)?;
        if used(&entries[index].source) {
            return Err(AppError::PoolItemInUse);
        }
        let entry = entries.remove(index);
        lock(&self.0.gains).remove(&entry.source.text());
        if let (true, Source::File(path)) = (entry.uploaded, &entry.source)
            && lock(&self.0.upload_dir).as_deref() == path.parent()
        {
            let _ = fs::remove_file(path);
        }
        Ok(())
    }

    /// Empties the pool but for the files browsers sent: there may be no
    /// other copy of them.
    pub fn clear(&self) {
        let mut entries = lock(&self.0.entries);
        entries.retain(|entry| entry.uploaded);
        let kept: Vec<String> = entries.iter().map(|entry| entry.source.text()).collect();
        lock(&self.0.gains).retain(|source, _| kept.contains(source));
    }

    /// Where files from browsers go. Those from earlier sessions are back in
    /// the pool.
    pub fn set_upload_dir(&self, dir: PathBuf, look: &Look) -> Result<()> {
        let mut files = Vec::new();
        for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|ending| ending == PARTIAL) {
                let _ = fs::remove_file(path);
            } else if path.is_file() {
                files.push(path);
            }
        }
        files.sort();
        *lock(&self.0.upload_dir) = Some(dir);
        self.insert(files.into_iter().map(Source::File).collect(), true, look)
    }

    /// Writes a file of `length` bytes that a browser sends under `name`, and
    /// adds it.
    pub fn upload(
        &self,
        name: &str,
        length: u64,
        content: &mut dyn Read,
        look: &Look,
    ) -> Result<()> {
        let name = safe_name(name).ok_or_else(|| AppError::BadUpload(name.to_string()))?;
        if lock(&self.0.entries).len() >= MAX_ITEMS {
            return Err(AppError::PoolFull(MAX_ITEMS));
        }
        let failed = |error: io::Error| AppError::UploadFailed(error.to_string());
        let dir = lock(&self.0.upload_dir)
            .clone()
            .ok_or_else(|| AppError::UploadFailed("no folder".to_string()))?;
        fs::create_dir_all(&dir).map_err(failed)?;
        let partial = dir.join(format!("{}.{PARTIAL}", self.next_id()));
        let path = receive(&partial, length, content)
            .and_then(|()| place(&partial, &dir, &name))
            .map_err(|error| {
                let _ = fs::remove_file(&partial);
                failed(error)
            })?;
        log::info("pool", format!("received {name}, {length} bytes"));
        self.insert(vec![Source::File(path)], true, look)
    }

    /// Ends all looking; its players must not outlive the app.
    pub fn stop(&self) {
        self.0.stop.store(true, Ordering::Relaxed);
        let deadline = Instant::now() + END_PATIENCE;
        while self.0.running.load(Ordering::Relaxed) > 0 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
    }
}

/// The message in German and English.
fn both(error: &AppError) -> [String; 2] {
    [error.message(Lang::De), error.message(Lang::En)]
}

fn receive(partial: &Path, length: u64, content: &mut dyn Read) -> io::Result<()> {
    let mut file = File::create_new(partial)?;
    let written = io::copy(&mut content.take(length), &mut file)?;
    if written != length {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    file.flush()
}

/// Gives the received file its name, or `name (2)` if there is one already.
fn place(partial: &Path, dir: &Path, name: &str) -> io::Result<PathBuf> {
    let given = Path::new(name);
    let stem = given.file_stem().unwrap_or_default().to_string_lossy();
    let ending = given.extension().unwrap_or_default().to_string_lossy();
    let mut path = dir.join(name);
    let mut number = 2;
    loop {
        // Reserves the name, so that two of the same do not meet.
        match File::create_new(&path) {
            Ok(_) => break,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                path = dir.join(format!("{stem} ({number}).{ending}"));
                number += 1;
            }
            Err(error) => return Err(error),
        }
    }
    fs::rename(partial, &path).inspect_err(|_| {
        let _ = fs::remove_file(&path);
    })?;
    Ok(path)
}

/// The name a sent file gets here: without folders and without what a file
/// system may refuse. `None` if it is not a media file.
fn safe_name(name: &str) -> Option<String> {
    let last = name.rsplit(['/', '\\']).next()?;
    let clean: String = last
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let path = Path::new(clean.trim());
    if !is_media(path) {
        return None;
    }
    let ending = path.extension()?.to_str()?;
    let mut stem = path.file_stem()?.to_str()?.trim_matches(['.', ' ']);
    while stem.len() > MAX_NAME {
        stem = &stem[..stem.char_indices().next_back()?.0];
    }
    // Windows keeps names such as `con` for devices.
    let device = stem.len() <= 4
        && ["con", "prn", "aux", "nul", "com", "lpt"]
            .iter()
            .any(|name| stem.to_ascii_lowercase().starts_with(name));
    let mark = if device { "_" } else { "" };
    (!stem.is_empty()).then(|| format!("{mark}{stem}.{ending}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found() -> Look {
        Arc::new(|source, _| {
            if source.name().starts_with("bad") {
                return Err(AppError::NoAudio(source.name()));
            }
            Ok(Contents {
                duration: 5.0,
                ..Contents::default()
            })
        })
    }

    fn settled(pool: &Pool) -> Vec<PoolItem> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let items = pool.state(Lang::En, |_| None);
            if items.iter().all(|item| item.status != PoolStatus::Loading) {
                return items;
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn file(name: &str) -> Source {
        Source::File(name.into())
    }

    #[test]
    fn a_full_pool_takes_what_fits_and_says_so() {
        let pool = Pool::default();
        let name = |number: usize| file(&format!("{number}.mp3"));
        pool.add((0..MAX_ITEMS - 1).map(name).collect(), &found())
            .unwrap();
        let added = pool.add(vec![name(1000), name(1001), name(3)], &found());
        assert!(matches!(added, Err(AppError::PoolFull(MAX_ITEMS))));
        // The one that fitted is looked at like the others, not left waiting.
        let items = settled(&pool);
        assert_eq!(items.len(), MAX_ITEMS);
        assert!(items.iter().all(|item| item.status == PoolStatus::Ready));
        assert_eq!(items[MAX_ITEMS - 1].file_name, "1000.mp3");
    }

    #[test]
    fn each_source_is_there_once_however_it_came() {
        let pool = Pool::default();
        pool.add(
            vec![file("a.mp3"), file("bad.mp4"), file("a.mp3")],
            &found(),
        )
        .unwrap();
        let items = settled(&pool);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].duration, Some(5.0));
        assert_eq!(items[1].status, PoolStatus::Failed);
        assert!(items[1].error.as_ref().unwrap().contains("no audio track"));
        assert!(matches!(
            pool.ready(items[1].id),
            Err(AppError::BadPoolItem)
        ));
        // An output opened one that is here and one that is not.
        pool.remember(&file("a.mp3"), Contents::default());
        pool.remember(&file("b.mp3"), Contents::default());
        assert_eq!(pool.state(Lang::En, |_| None).len(), 3);
        assert_eq!(pool.ready(items[0].id).unwrap().0, file("a.mp3"));
    }

    #[test]
    fn what_failed_or_broke_off_is_tried_again() {
        let pool = Pool::default();
        // It did not open on an output, and is there to be tried again.
        pool.fail(&file("a.mp3"), &AppError::StreamBroke("a".to_string()));
        let item = &pool.state(Lang::En, |_| None)[0];
        assert_eq!(item.status, PoolStatus::Failed);
        assert!(item.error.is_some());
        let id = item.id;
        pool.retry(id, &found()).unwrap();
        let item = &settled(&pool)[0];
        assert_eq!((item.status, &item.error), (PoolStatus::Ready, &None));
        // Broken off while it played: it stays usable and says why.
        pool.set_clip(id, Some(1.0), None).unwrap();
        pool.set_gain(id, 90.0).unwrap();
        pool.fail(&file("a.mp3"), &AppError::StreamBroke("a".to_string()));
        assert!(pool.has_failed(&file("a.mp3")));
        let item = &pool.state(Lang::En, |_| None)[0];
        assert_eq!(item.status, PoolStatus::Ready);
        assert!(item.error.is_some() && pool.queueable(id).is_ok());
        pool.retry(id, &found()).unwrap();
        let item = &settled(&pool)[0];
        assert_eq!((item.id, item.clip_start), (id, Some(1.0)));
        assert_eq!(item.gain, MAX_GAIN);
        assert!(!pool.has_failed(&file("a.mp3")));
        assert!(matches!(
            pool.retry(99, &found()),
            Err(AppError::BadPoolItem)
        ));
    }

    #[test]
    fn what_an_output_plays_stays() {
        let pool = Pool::default();
        pool.remember(&file("a.mp3"), Contents::default());
        let id = pool.state(Lang::En, |_| None)[0].id;
        assert!(matches!(
            pool.remove(id, |source| *source == file("a.mp3")),
            Err(AppError::PoolItemInUse)
        ));
        pool.remove(id, |_| false).unwrap();
        assert!(pool.state(Lang::En, |_| None).is_empty());
        assert!(matches!(
            pool.remove(id, |_| false),
            Err(AppError::BadPoolItem)
        ));
    }

    #[test]
    fn sent_files_are_kept_until_they_are_removed() {
        let dir =
            std::env::temp_dir().join(format!("audio-sync-route-upload-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let pool = Pool::default();
        pool.set_upload_dir(dir.clone(), &found()).unwrap();
        for _ in 0..2 {
            pool.upload("../x/ton.mp3", 3, &mut &b"abc"[..], &found())
                .unwrap();
        }
        // Broken off, or no media file: nothing stays behind.
        assert!(
            pool.upload("kurz.mp3", 9, &mut &b"abc"[..], &found())
                .is_err()
        );
        assert!(matches!(
            pool.upload("skript.sh", 3, &mut &b"abc"[..], &found()),
            Err(AppError::BadUpload(_))
        ));
        assert_eq!(fs::read(dir.join("ton.mp3")).unwrap(), b"abc");
        assert_eq!(fs::read(dir.join("ton (2).mp3")).unwrap(), b"abc");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);

        pool.remember(&file("/a/other.mp3"), Contents::default());
        pool.clear();
        let items = settled(&pool);
        assert!(items.len() == 2 && items.iter().all(|item| item.uploaded));
        pool.remove(items[0].id, |_| false).unwrap();

        fs::write(dir.join("7.part"), b"x").unwrap();
        let next = Pool::default();
        next.set_upload_dir(dir.clone(), &found()).unwrap();
        assert_eq!(settled(&next).len(), 1);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn names_from_elsewhere_are_made_safe() {
        assert_eq!(safe_name("Ton 1.mp3").as_deref(), Some("Ton 1.mp3"));
        assert_eq!(safe_name("..\\..\\a:b?.flac").as_deref(), Some("a_b_.flac"));
        assert_eq!(safe_name("/etc/.mp3"), None);
        assert_eq!(safe_name("...mp3"), None);
        assert_eq!(safe_name("con.mp3").as_deref(), Some("_con.mp3"));
        assert_eq!(safe_name("a.exe"), None);
        let long = safe_name(&format!("{}.mp3", "ä".repeat(300))).unwrap();
        assert!(long.len() <= MAX_NAME + 4 && long.ends_with("ä.mp3"));
    }
}
