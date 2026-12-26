//! Videos of sites like YouTube, fetched once for everybody.
//!
//! Every output, every further picture window and every browser would
//! otherwise ask the site on its own, and sites soon refuse that. So yt-dlp
//! is asked once what there is, and fetches the picture and each language
//! once into the cache. What plays reads these files, also while they are
//! still growing: mpv gets them from a small server on this machine, whose
//! readers wait for what has not arrived yet (see `growing`).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs::{self, File};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{AppError, Result};
use crate::growing::{self, Content, Growth};
use crate::http::{file_response, send_file};
use crate::log;
use crate::waveform::{end, stream_key};

/// Videos kept in the cache that neither an output nor the pool uses; those
/// not used for the longest time go first.
pub const DEFAULT_KEPT: usize = 10;
/// Not used for this long, a video goes in any case.
const KEPT_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// More languages than there can be outputs are not needed.
const MAX_LANGUAGES: usize = 8;
/// The most lines a picture has unless the user wants another number. Larger
/// ones take a lot of time, space and computing.
pub const DEFAULT_MAX_HEIGHT: u32 = 1080;
/// Looking up a video includes solving the site's riddles, which takes a while.
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(90);
const PAGE_TIMEOUT: Duration = Duration::from_secs(10);
/// This much of a file has to be there before it is played, in bytes.
const HEAD: u64 = 512 * 1024;
/// Going on in another file, this share of it has to be there beyond the place.
const AHEAD: f64 = 0.02;
/// A video no output uses any more is not fetched to the end.
const UNUSED_PATIENCE: Duration = Duration::from_secs(60);
/// What was live, or could not be reached, may be a video to fetch later.
const ASK_AGAIN: Duration = Duration::from_secs(120);
/// Ending the app waits this long for yt-dlp to be gone.
const END_PATIENCE: Duration = Duration::from_secs(1);
const LOOK: Duration = Duration::from_millis(50);
const MANIFEST: &str = "video.json";
const INFO: &str = "info.json";

/// One file of a video.
#[derive(Debug)]
pub struct Part {
    path: PathBuf,
    /// Its length once whole, in bytes, if the site told it.
    total: Option<u64>,
    /// About how long it is, to show the progress.
    estimate: Option<u64>,
    growth: Growth,
    /// Its name on the server on this machine. Not to be guessed.
    token: String,
    pub lang: Option<String>,
}

impl Part {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Stands for this file among others, in 16 hex digits.
    pub fn key(&self) -> String {
        stream_key(&self.path.display().to_string(), 0)
    }

    pub fn is_whole(&self) -> bool {
        self.growth.is_done()
    }

    pub fn content(&self) -> Option<Content> {
        let file = growing::open(&self.path).ok()?;
        match self.total {
            Some(total) => Some(Content::growing(file, self.growth.clone(), total)),
            None if self.is_whole() => Content::whole(file).ok(),
            None => None,
        }
    }

    /// Enough is there to begin with. A file whose table of contents comes
    /// last, or whose length is not known, has to be whole.
    fn is_playable(&self) -> bool {
        if self.is_whole() {
            return true;
        }
        let Some(total) = self.total else {
            return false;
        };
        if growing::length(&self.path) < HEAD.min(total) {
            return false;
        }
        let mut head = vec![0; 64 * 1024];
        let count = growing::open(&self.path)
            .and_then(|mut file| file.read(&mut head))
            .unwrap_or(0);
        can_begin(&head[..count])
    }
}

/// Whether a file that begins like this can be played from its start on.
fn can_begin(head: &[u8]) -> bool {
    // WebM and Matroska.
    if head.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        return true;
    }
    // MP4: a list of boxes; `moov` says what is in `mdat`.
    let mut at = 0;
    while let Some(start) = head.get(at..at + 8) {
        match &start[4..] {
            b"moov" => return true,
            b"mdat" => return false,
            _ => {}
        }
        let size = u32::from_be_bytes([start[0], start[1], start[2], start[3]]) as usize;
        if size < 8 {
            return false;
        }
        at += size;
    }
    false
}

/// A video in the cache, whole or on its way.
#[derive(Debug)]
pub struct Download {
    pub url: String,
    pub title: Option<String>,
    pub has_video: bool,
    /// Lines of the picture, if the site told them.
    pub height: Option<u32>,
    /// The heights the site offers, from low to high. `None` for a video an
    /// earlier version of the app has kept: that took at most 1080 lines.
    pub heights: Option<Vec<u32>>,
    /// The picture, or picture and sound in one, or only sound.
    main: Arc<Part>,
    main_has_audio: bool,
    /// Further sound, one file per language.
    audio: Vec<Arc<Part>>,
}

impl Download {
    /// The files an output opens: one to start with and those whose sound is
    /// added. Without `picture`, the picture's file is left out if it can be.
    /// The audio tracks are numbered the same either way.
    pub fn files(&self, picture: bool) -> (&Part, &[Arc<Part>]) {
        match self.audio.split_first() {
            Some((first, rest)) if !picture && !self.main_has_audio => (first, rest),
            _ => (&self.main, &self.audio),
        }
    }

    /// The file that holds audio track `track` and its number in there.
    pub fn sound(&self, track: i64) -> Option<(&Part, i64)> {
        if self.audio.is_empty() {
            return self.main_has_audio.then_some((&*self.main, track));
        }
        let index = usize::try_from(track).ok()?.checked_sub(1)?;
        if !self.main_has_audio {
            return self.audio.get(index).map(|part| (&**part, 1));
        }
        match index {
            0 => Some((&self.main, 1)),
            _ => self.audio.get(index - 1).map(|part| (&**part, 1)),
        }
    }

    pub fn picture(&self) -> Option<&Part> {
        self.has_video.then_some(&*self.main)
    }

    /// Whether this is what `limit` asks for, as far as the site has it.
    pub fn fits(&self, limit: Option<u32>) -> bool {
        match &self.heights {
            _ if !self.has_video => true,
            None => limit == Some(DEFAULT_MAX_HEIGHT),
            Some(heights) => {
                chosen_height(heights, limit).is_none_or(|height| self.height == Some(height))
            }
        }
    }

    /// Enough is there to go on at `share` (0 to 1) of its length.
    fn reaches(&self, share: f64) -> bool {
        self.parts().all(|part| {
            part.is_whole()
                || part.total.is_some_and(|total| {
                    let needed = total as f64 * (share + AHEAD);
                    growing::length(&part.path) as f64 >= needed.min(total as f64)
                })
        })
    }

    fn parts(&self) -> impl Iterator<Item = &Arc<Part>> {
        std::iter::once(&self.main).chain(&self.audio)
    }

    fn is_whole(&self) -> bool {
        self.parts().all(|part| part.is_whole())
    }

    fn is_failed(&self) -> bool {
        self.parts().any(|part| part.growth.is_failed())
    }

    /// The date of its manifest says when it was last used.
    fn note_use(&self) {
        if let Some(folder) = self.main.path.parent()
            && let Ok(manifest) = fs::File::options().append(true).open(folder.join(MANIFEST))
        {
            let _ = manifest.set_modified(SystemTime::now());
        }
    }

    fn is_playable(&self) -> bool {
        self.parts().all(|part| part.is_playable())
    }

    /// How large all of it is, in bytes; before it is here as far as the site told.
    pub fn size(&self) -> Option<u64> {
        self.parts()
            .map(|part| {
                if part.is_whole() {
                    Some(growing::length(&part.path))
                } else {
                    part.total.or(part.estimate)
                }
            })
            .sum()
    }

    /// Percent that is here, 100 once all of it is. `None` if the length is not known.
    fn arrived(&self) -> Option<u8> {
        if self.is_whole() {
            Some(100)
        } else {
            self.percent()
        }
    }

    /// Percent that has arrived.
    fn percent(&self) -> Option<u8> {
        let (mut there, mut all) = (0, 0);
        for part in self.parts() {
            let length = growing::length(&part.path);
            let total = if part.is_whole() {
                length
            } else {
                part.total.or(part.estimate)?
            };
            there += length.min(total);
            all += total;
        }
        // Not finished before it is.
        (all > 0).then(|| u8::try_from(there * 100 / all).unwrap_or(100).min(99))
    }
}

/// What is being fetched, for the interface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadState {
    /// Null while the site is still being asked, or if the length is not known.
    pub percent: Option<u8>,
    /// Playback has to wait for it.
    pub waiting: bool,
}

/// What is kept beside the files to find them again in the next session.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    url: String,
    #[serde(default)]
    title: Option<String>,
    has_video: bool,
    #[serde(default)]
    height: Option<u32>,
    #[serde(default)]
    heights: Option<Vec<u32>>,
    main_has_audio: bool,
    main: String,
    audio: Vec<(String, Option<String>)>,
}

struct Kept(usize);

impl Default for Kept {
    fn default() -> Self {
        Self(DEFAULT_KEPT)
    }
}

/// The most lines a picture may have; `None` for the best there is.
struct MaxHeight(Option<u32>);

impl Default for MaxHeight {
    fn default() -> Self {
        Self(Some(DEFAULT_MAX_HEIGHT))
    }
}

#[derive(Default)]
struct Shared {
    dir: Mutex<Option<PathBuf>>,
    /// One address can be here several times, with pictures of different heights.
    entries: Mutex<Vec<Arc<Download>>>,
    max_height: Mutex<MaxHeight>,
    /// How many videos nobody uses are kept.
    kept: Mutex<Kept>,
    /// The most kbit/s the sound of a video may have; `None` for the best there is.
    max_sound: Mutex<Option<u32>>,
    /// Addresses that turned out to be nothing for yt-dlp, and when.
    direct: Mutex<HashMap<String, Instant>>,
    /// Held while one address is looked up, so that two that want the same do
    /// not both ask the site.
    turn: Mutex<()>,
    /// Somebody waits for a video that cannot be played yet.
    waiting: AtomicBool,
    cancelled: AtomicBool,
    /// Addresses turned away as copy-protected; only these are opened in the browser.
    protected: Mutex<HashSet<String>>,
    stop: AtomicBool,
    /// Addresses of videos that broke off, and why.
    broken: Mutex<Vec<(String, String)>>,
    /// Port of the server on this machine, once it runs.
    port: Mutex<Option<u16>>,
}

#[derive(Clone, Default)]
pub struct Downloads(Arc<Shared>);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Says that somebody waits, until dropped.
struct Waiting<'a>(&'a AtomicBool);

impl<'a> Waiting<'a> {
    fn begin(flag: &'a AtomicBool) -> Self {
        flag.store(true, Ordering::Relaxed);
        Self(flag)
    }
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

impl Downloads {
    /// Where the videos are kept. Whole ones from earlier sessions are used
    /// again, what broke off is removed.
    pub fn set_dir(&self, dir: PathBuf) {
        let mut found = Vec::new();
        for folder in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let folder = folder.path();
            match read_manifest(&folder) {
                Some(entry) => found.push(entry),
                None => drop(fs::remove_dir_all(&folder)),
            }
        }
        lock(&self.0.entries).extend(found.into_iter().map(Arc::new));
        *lock(&self.0.dir) = Some(dir);
        self.prune();
    }

    /// The most lines a picture may have; `None` for the best there is.
    pub fn max_height(&self) -> Option<u32> {
        lock(&self.0.max_height).0
    }

    /// Applies to what is fetched from now on. Gives the value before.
    pub fn set_max_height(&self, height: Option<u32>) -> Option<u32> {
        std::mem::replace(&mut lock(&self.0.max_height).0, height)
    }

    /// How many videos are kept that neither an output nor the pool uses.
    pub fn set_kept(&self, count: usize) {
        lock(&self.0.kept).0 = count;
        self.prune();
    }

    /// The most kbit/s sound may have; `None` for the best there is.
    pub fn max_sound(&self) -> Option<u32> {
        *lock(&self.0.max_sound)
    }

    /// Applies to what is fetched from now on.
    pub fn set_max_sound(&self, rate: Option<u32>) {
        *lock(&self.0.max_sound) = rate;
    }

    /// The video at `url` if it is here or on its way, best with the picture
    /// that is wanted now.
    pub fn known(&self, url: &str) -> Option<Arc<Download>> {
        self.fitting(url).or_else(|| self.find(url, |_| true))
    }

    fn fitting(&self, url: &str) -> Option<Arc<Download>> {
        let limit = self.max_height();
        self.find(url, |download| download.fits(limit))
    }

    fn find(&self, url: &str, wanted: impl Fn(&Download) -> bool) -> Option<Arc<Download>> {
        lock(&self.0.entries)
            .iter()
            .rev()
            .find(|download| download.url == url && !download.is_failed() && wanted(download))
            .cloned()
    }

    fn forget(&self, download: &Arc<Download>) {
        lock(&self.0.entries).retain(|entry| !Arc::ptr_eq(entry, download));
    }

    /// Like `obtain`, but waits until playback can go on at `place`, a share
    /// (0 to 1) of the length that may move meanwhile.
    pub fn obtain_at(
        &self,
        url: &str,
        ytdl: Option<PathBuf>,
        place: &dyn Fn() -> f64,
    ) -> Result<Option<Arc<Download>>> {
        let Some(download) = self.obtain(url, ytdl)? else {
            return Ok(None);
        };
        // Without the turn: another video can be opened in the meantime.
        let _waiting = Waiting::begin(&self.0.waiting);
        self.wait(&download, &|| {
            download.reaches(place()) || !download.fits(self.max_height())
        })?;
        Ok(Some(download))
    }

    /// Gets the video at `url` as far as it can be played, which takes a
    /// moment. `None` if it is not one to fetch: a file or stream mpv opens
    /// itself, or something live.
    pub fn obtain(&self, url: &str, ytdl: Option<PathBuf>) -> Result<Option<Arc<Download>>> {
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return Ok(None);
        }
        if crate::ytdl::is_protected_site(url) {
            return Err(self.protected(url));
        }
        let _turn = lock(&self.0.turn);
        let Some(dir) = lock(&self.0.dir).clone() else {
            return Ok(None);
        };
        self.0.cancelled.store(false, Ordering::Relaxed);
        let _waiting = Waiting::begin(&self.0.waiting);
        let download = match self.fitting(url) {
            Some(download) => {
                download.note_use();
                download
            }
            None => {
                let asked = lock(&self.0.direct).get(url).copied();
                if asked.is_some_and(|asked| asked.elapsed() < ASK_AGAIN) {
                    return Ok(None);
                }
                let ytdl = ytdl.unwrap_or_else(|| PathBuf::from("yt-dlp"));
                let Some(download) = self.begin(url, &ytdl, &dir)? else {
                    lock(&self.0.direct).insert(url.to_string(), Instant::now());
                    return Ok(None);
                };
                download
            }
        };
        self.wait(&download, &|| download.is_playable())?;
        Ok(Some(download))
    }

    /// Waits for `ready`, unless the video fails or is given up.
    fn wait(&self, download: &Arc<Download>, ready: &dyn Fn() -> bool) -> Result<()> {
        loop {
            if download.is_failed() {
                let mut broken = lock(&self.0.broken);
                let why = broken
                    .iter()
                    .position(|(url, _)| *url == download.url)
                    .map(|index| broken.remove(index).1);
                return Err(crate::ytdl::failed(why.unwrap_or_default()));
            }
            if ready() {
                return Ok(());
            }
            if self.is_cancelled() {
                // Its writers see that nobody wants it.
                self.forget(download);
                for part in download.parts().filter(|part| !part.is_whole()) {
                    part.growth.finish(false);
                }
                return Err(AppError::Cancelled);
            }
            thread::sleep(LOOK);
        }
    }

    fn is_cancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::Relaxed) || self.0.stop.load(Ordering::Relaxed)
    }

    /// Asks the site what there is and starts fetching it.
    fn begin(&self, url: &str, ytdl: &Path, dir: &Path) -> Result<Option<Arc<Download>>> {
        if !is_page(url) {
            log::info("download", format!("{url} is opened by mpv directly"));
            return Ok(None);
        }
        // Another folder each time: one that broke off may still be written to.
        let folder = dir.join(format!("{}-{}", stream_key(url, 0), &token()[..6]));
        let failed = |error: std::io::Error| AppError::SiteFailed(error.to_string());
        fs::create_dir_all(&folder).map_err(failed)?;
        let outcome = self.look_up(url, ytdl, &folder);
        let plan = match outcome {
            Ok(Some(plan)) => plan,
            other => {
                let _ = fs::remove_dir_all(&folder);
                return other.map(|_| None);
            }
        };
        let download = Arc::new(plan.download(url, &folder));
        // Before anything is fetched, so that the oldest make room for it.
        lock(&self.0.entries).push(Arc::clone(&download));
        self.prune();
        self.fetch(&download, &plan, ytdl, &folder);
        Ok(Some(download))
    }

    /// Asks the site which videos the playlist at `url` holds, without
    /// fetching anything. At most `limit` of them, in the list's order.
    pub fn playlist(&self, url: &str, ytdl: Option<PathBuf>, limit: usize) -> Result<Vec<String>> {
        if crate::ytdl::is_protected_site(url) {
            return Err(self.protected(url));
        }
        static ASKED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let number = ASKED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let answer = std::env::temp_dir().join(format!(
            "audio-sync-route-playlist-{}-{number}.json",
            std::process::id()
        ));
        let started = Instant::now();
        let ytdl = ytdl.unwrap_or_else(|| PathBuf::from("yt-dlp"));
        let mut command = Command::new(&ytdl);
        command.args(crate::ytdl::arguments_for(&ytdl));
        command
            .args(["--dump-single-json", "--flat-playlist", "--playlist-end"])
            .arg(limit.to_string())
            .args(["--socket-timeout", "15", "--", url]);
        let outcome = run(command, &answer, &|| started.elapsed() > LOOKUP_TIMEOUT);
        let info = fs::read(&answer).ok();
        let _ = fs::remove_file(&answer);
        match outcome {
            Ok(()) => {}
            Err(Failure::NotStarted(_)) => return Ok(Vec::new()),
            Err(Failure::Said(why)) if why.contains("Unsupported URL") => return Ok(Vec::new()),
            Err(Failure::Said(why)) => return Err(crate::ytdl::failed(why)),
        }
        let info: Value = info
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .ok_or_else(|| AppError::SiteFailed("yt-dlp: no JSON".to_string()))?;
        Ok(playlist_entries(&info, limit))
    }

    fn look_up(&self, url: &str, ytdl: &Path, folder: &Path) -> Result<Option<Plan>> {
        log::info("download", format!("asking the site about {url}"));
        let started = Instant::now();
        let answer = folder.join("answer.json");
        let mut command = Command::new(ytdl);
        command.args(crate::ytdl::arguments_for(ytdl));
        command
            // The user's own settings apply here: a site may want their login.
            .args(["--dump-single-json", "--no-playlist", "--playlist-items"])
            .args(["1", "--socket-timeout", "15", "--", url]);
        let stopped = || self.is_cancelled() || started.elapsed() > LOOKUP_TIMEOUT;
        match run(command, &answer, &stopped) {
            Ok(()) => {}
            Err(_) if self.is_cancelled() => return Err(AppError::Cancelled),
            // mpv says what is wrong if it cannot open the address either.
            Err(Failure::NotStarted(error)) => {
                log::warning("yt-dlp", format!("could not be started: {error}"));
                return Ok(None);
            }
            Err(Failure::Said(why)) if why.contains("Unsupported URL") => return Ok(None),
            Err(Failure::Said(why)) if crate::ytdl::is_protection(&why) => {
                log::warning("yt-dlp", why);
                return Err(self.protected(url));
            }
            Err(Failure::Said(why)) => return Err(crate::ytdl::failed(why)),
        }
        let info: Value = fs::read(&answer)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .ok_or_else(|| AppError::SiteFailed("yt-dlp: no JSON".to_string()))?;
        let _ = fs::remove_file(&answer);
        // Of a playlist the first video, which another day may be another one.
        let list = info.get("entries").and_then(Value::as_array);
        let video = match list {
            Some(entries) => entries.iter().find(|entry| entry.is_object()),
            None => Some(&info),
        };
        let Some(video) = video else {
            return Err(AppError::SiteFailed("yt-dlp: empty playlist".to_string()));
        };
        let Some(mut plan) = Plan::of(video, self.max_height(), self.max_sound()) else {
            log::info("download", "live or without an end: opened by mpv directly");
            return Ok(None);
        };
        plan.keep = list.is_none();
        fs::write(folder.join(INFO), video.to_string())
            .map_err(|error| AppError::SiteFailed(error.to_string()))?;
        log::info(
            "download",
            format!(
                "found after {:.1} s: {}",
                started.elapsed().as_secs_f64(),
                plan.describe()
            ),
        );
        Ok(Some(plan))
    }

    /// Fetches the parts in the background: the first one and, beside it, the
    /// languages one after the other.
    fn fetch(&self, download: &Arc<Download>, plan: &Plan, ytdl: &Path, folder: &Path) {
        let parts: Vec<(Arc<Part>, String)> = download
            .parts()
            .cloned()
            .zip(plan.parts.iter().map(|part| part.format.clone()))
            .collect();
        let mut queues = vec![parts];
        let languages = queues[0].split_off(1);
        queues.push(languages);
        // Both share the user's limit; sound needs far less than a picture.
        let shares = if queues[1].is_empty() {
            [1.0, 0.0]
        } else {
            [0.85, 0.15]
        };
        for (queue, share) in queues
            .into_iter()
            .zip(shares)
            .filter(|(queue, _)| !queue.is_empty())
        {
            let job = Job {
                downloads: self.clone(),
                download: Arc::downgrade(download),
                ytdl: ytdl.to_path_buf(),
                folder: folder.to_path_buf(),
                keep: plan.keep,
                share,
            };
            let first = Arc::clone(&queue[0].0);
            let started = thread::Builder::new()
                .name("download".to_string())
                .spawn(move || job.run(&queue));
            if started.is_err() {
                first.growth.finish(false);
            }
        }
    }

    fn protected(&self, url: &str) -> AppError {
        lock(&self.0.protected).insert(url.to_string());
        AppError::Protected(url.to_string())
    }

    /// Whether `url` was turned away because it is copy-protected.
    pub fn is_protected(&self, url: &str) -> bool {
        lock(&self.0.protected).contains(url)
    }

    /// Gives up what is being waited for.
    pub fn cancel(&self) {
        self.0.cancelled.store(true, Ordering::Relaxed);
    }

    /// Ends all work; its programs must not outlive the app.
    pub fn stop(&self) {
        self.0.stop.store(true, Ordering::Relaxed);
        // They are ended by their own threads, which the app must not outrun.
        let deadline = Instant::now() + END_PATIENCE;
        while RUNNING.load(Ordering::Relaxed) > 0 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn state(&self) -> Option<DownloadState> {
        let waiting = self.0.waiting.load(Ordering::Relaxed);
        let running = lock(&self.0.entries)
            .iter()
            // The newest is the one somebody waits for.
            .rev()
            .find(|download| !download.is_whole() && !download.is_failed())
            .cloned();
        (waiting || running.is_some()).then(|| DownloadState {
            percent: running.and_then(|download| download.percent()),
            waiting,
        })
    }

    /// How much of the video at `url` is on this machine, in percent. `None`
    /// if the app does not fetch it.
    pub fn arrived(&self, url: &str) -> Option<u8> {
        self.known(url)?.arrived()
    }

    /// The videos that broke off after they could be played, by address, and
    /// why. Each is told once.
    pub fn take_broken(&self) -> Vec<(String, String)> {
        // Whoever waits for it gets the reason as the answer.
        if self.0.waiting.load(Ordering::Relaxed) {
            return Vec::new();
        }
        std::mem::take(&mut *lock(&self.0.broken))
    }

    /// What mpv is asked to open for a part: the file, or while it grows its
    /// address on this machine.
    pub fn location(&self, part: &Part) -> Result<String> {
        if part.is_whole() {
            return Ok(part.path.display().to_string());
        }
        Ok(format!("http://127.0.0.1:{}/{}", self.port()?, part.token))
    }

    /// Starts the server on this machine when it is first needed.
    fn port(&self) -> Result<u16> {
        let mut port = lock(&self.0.port);
        if let Some(port) = *port {
            return Ok(port);
        }
        let failed = |error: String| AppError::Internal(error);
        let server = tiny_http::Server::http("127.0.0.1:0").map_err(|e| failed(e.to_string()))?;
        let chosen = server
            .server_addr()
            .to_ip()
            .map(|address| address.port())
            .ok_or_else(|| failed("no port".to_string()))?;
        let shared = Arc::downgrade(&self.0);
        thread::Builder::new()
            .name("download-server".to_string())
            .spawn(move || hand_out(&server, &shared))
            .map_err(AppError::Spawn)?;
        *port = Some(chosen);
        Ok(chosen)
    }

    fn part(&self, token: &str) -> Option<Arc<Part>> {
        lock(&self.0.entries)
            .iter()
            .flat_map(|download| download.parts())
            .find(|part| part.token == token)
            .cloned()
    }

    /// Removes the oldest videos nobody uses, and those that broke off.
    fn prune(&self) {
        let mut entries = lock(&self.0.entries);
        let unused = |download: &Arc<Download>| Arc::strong_count(download) == 1;
        let mut old: Vec<(SystemTime, PathBuf)> = entries
            .iter()
            .filter(|download| unused(download) && download.is_whole())
            .filter_map(|download| {
                let folder = download.main.path.parent()?.to_path_buf();
                let used = fs::metadata(folder.join(MANIFEST))
                    .and_then(|manifest| manifest.modified())
                    .unwrap_or(SystemTime::UNIX_EPOCH);
                Some((used, folder))
            })
            .collect();
        old.sort();
        let surplus = old.len().saturating_sub(lock(&self.0.kept).0);
        for (index, (used, folder)) in old.into_iter().enumerate() {
            let expired = used.elapsed().is_ok_and(|since| since > KEPT_FOR);
            if index >= surplus && !expired {
                continue;
            }
            entries.retain(|download| download.main.path.parent() != Some(&folder));
            let _ = fs::remove_dir_all(folder);
        }
    }
}

/// Fetches some parts of a video, one after the other.
struct Job {
    downloads: Downloads,
    /// Weak, so that it shows whether an output still uses the video.
    download: Weak<Download>,
    ytdl: PathBuf,
    folder: PathBuf,
    keep: bool,
    /// Its part of the user's limit for transfers, 1 for all of it.
    share: f64,
}

impl Job {
    fn run(&self, queue: &[(Arc<Part>, String)]) {
        let mut wanted_at = Instant::now();
        let last_used = Mutex::new(&mut wanted_at);
        let stopped = |part: &Part| {
            let shared = &self.downloads.0;
            // One user is the list of videos itself.
            if self.download.strong_count() > 1 || shared.waiting.load(Ordering::Relaxed) {
                **lock(&last_used) = Instant::now();
            }
            shared.stop.load(Ordering::Relaxed)
                || part.growth.is_failed()
                || lock(&last_used).elapsed() > UNUSED_PATIENCE
        };
        for (part, format) in queue {
            let started = Instant::now();
            let fetched = self
                .fetch(part, format, &|| stopped(part))
                // Sites drop connections now and then; it goes on where it broke off.
                .or_else(|why| {
                    if stopped(part) {
                        return Err(why);
                    }
                    log::warning("yt-dlp", format!("trying again after: {why}"));
                    self.fetch(part, format, &|| stopped(part))
                });
            match fetched {
                Ok(()) => {
                    log::info(
                        "download",
                        format!(
                            "format {format}: {:.1} MB in {:.1} s",
                            growing::length(&part.path) as f64 / 1e6,
                            started.elapsed().as_secs_f64()
                        ),
                    );
                    part.growth.finish(true);
                }
                Err(why) => {
                    if stopped(part) {
                        log::info("download", format!("format {format} was given up"));
                    } else {
                        log::error("yt-dlp", format!("format {format} failed: {why}"));
                        if let Some(download) = self.download.upgrade() {
                            lock(&self.downloads.0.broken).push((download.url.clone(), why));
                        }
                    }
                    self.give_up(queue);
                    return;
                }
            }
        }
        if let Some(download) = self.download.upgrade()
            && download.is_whole()
            && self.keep
        {
            // Without it the video is only fetched again next time.
            let _ = write_manifest(&self.folder, &download);
        }
    }

    fn fetch(
        &self,
        part: &Part,
        format: &str,
        stopped: &dyn Fn() -> bool,
    ) -> std::result::Result<(), String> {
        let mut command = Command::new(&self.ytdl);
        command.args(crate::ytdl::arguments_for(&self.ytdl));
        command
            // What was set for the site is in the answer already; the rest could
            // put the file elsewhere.
            .args(["--ignore-config", "--quiet", "--no-mtime"])
            // Would write the file anew while it is being played.
            .args(["--fixup", "never"])
            .args(["--socket-timeout", "15", "--load-info-json"])
            .arg(self.folder.join(INFO))
            .args(
                crate::throttle::limit()
                    .map(|limit| format!("--limit-rate={:.0}", limit as f64 * self.share)),
            )
            .args(["--format", format, "--output"])
            // `%` begins a field of yt-dlp's file name patterns.
            .arg(part.path.display().to_string().replace('%', "%%"));
        let output = self.folder.join(format!("{}.out", part.token));
        let outcome = run(command, &output, stopped);
        let _ = fs::remove_file(output);
        match outcome {
            Ok(()) if part.path.is_file() => Ok(()),
            Ok(()) => Err("yt-dlp: no file".to_string()),
            Err(Failure::Said(why)) => Err(why),
            Err(Failure::NotStarted(error)) => Err(error.to_string()),
        }
    }

    /// The video is of no use any more: the next one who asks begins anew.
    fn give_up(&self, queue: &[(Arc<Part>, String)]) {
        for (part, _) in queue.iter().filter(|(part, _)| !part.is_whole()) {
            part.growth.finish(false);
        }
        if let Some(download) = self.download.upgrade() {
            // The other half as well; its job sees it and ends.
            for part in download.parts().filter(|part| !part.is_whole()) {
                part.growth.finish(false);
            }
            self.downloads.forget(&download);
        }
        let _ = fs::remove_dir_all(&self.folder);
    }
}

/// Answers mpv's requests until the app lets go of the downloads.
fn hand_out(server: &tiny_http::Server, shared: &Weak<Shared>) {
    loop {
        let request = server.recv_timeout(Duration::from_millis(500));
        let Some(downloads) = shared.upgrade().map(Downloads) else {
            return;
        };
        if downloads.0.stop.load(Ordering::Relaxed) {
            return;
        }
        let Ok(Some(request)) = request else {
            continue;
        };
        let content = downloads
            .part(request.url().trim_start_matches('/'))
            .and_then(|part| part.content());
        let range = request
            .headers()
            .iter()
            .find(|header| header.field.equiv("Range"))
            .map(|header| header.value.as_str().to_string());
        let Some(content) = content else {
            let _ = request.respond(tiny_http::Response::empty(404));
            continue;
        };
        let answer = file_response(content, "application/octet-stream", range.as_deref(), false);
        if let Some(part) = answer.file {
            send_file(request, answer.status, &answer.content_type, part, false);
        }
    }
}

/// How many yt-dlp are running.
static RUNNING: AtomicUsize = AtomicUsize::new(0);

/// The addresses of the videos in what yt-dlp tells about a playlist.
/// Nothing for a single video.
fn playlist_entries(info: &Value, limit: usize) -> Vec<String> {
    let Some(entries) = info.get("entries").and_then(Value::as_array) else {
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|entry| {
            ["url", "webpage_url"]
                .iter()
                .filter_map(|key| entry.get(key)?.as_str())
                .find(|url| url.starts_with("https://") || url.starts_with("http://"))
        })
        .map(str::to_string)
        .take(limit)
        .collect()
}

enum Failure {
    NotStarted(std::io::Error),
    /// What the program gave as the reason.
    Said(String),
}

/// Runs yt-dlp to its end with its answer going into the file `to`. What it
/// warns of goes into the log.
fn run(
    mut command: Command,
    to: &Path,
    stopped: &dyn Fn() -> bool,
) -> std::result::Result<(), Failure> {
    let complaints = to.with_extension("err");
    let output = File::create(to).map_err(Failure::NotStarted)?;
    let errors = File::create(&complaints).map_err(Failure::NotStarted)?;
    command.stdin(Stdio::null()).stdout(output).stderr(errors);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().map_err(Failure::NotStarted)?;
    RUNNING.fetch_add(1, Ordering::Relaxed);
    let success = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if !stopped() => thread::sleep(LOOK),
            _ => {
                end(&mut child);
                break false;
            }
        }
    };
    RUNNING.fetch_sub(1, Ordering::Relaxed);
    let said = fs::read(&complaints).unwrap_or_default();
    let said = String::from_utf8_lossy(&said);
    let _ = fs::remove_file(&complaints);
    for line in said.lines().filter(|line| line.starts_with("WARNING")) {
        log::warning("yt-dlp", line);
    }
    if success {
        Ok(())
    } else {
        Err(Failure::Said(reason(&said)))
    }
}

/// The reason in what yt-dlp prints when it fails.
fn reason(said: &str) -> String {
    let line = said
        .lines()
        .rev()
        .find_map(|line| line.trim().strip_prefix("ERROR:"))
        .or_else(|| said.lines().rev().find(|line| !line.trim().is_empty()))
        .unwrap_or("yt-dlp gave no answer in time");
    // What follows is advice for its command line and for its own bug reports.
    let end = ["; please report", ". Use --", " See  https", "; see  https"]
        .iter()
        .filter_map(|mark| line.find(mark))
        .min()
        .unwrap_or(line.len());
    let line = line[..end].trim();
    if crate::ytdl::lacks_javascript(said) {
        return format!("{line} {}", crate::ytdl::NO_JAVASCRIPT);
    }
    line.to_string()
}

/// Whether `url` leads to a web page. Films and streams are left to mpv.
fn is_page(url: &str) -> bool {
    let answer = ureq::AgentBuilder::new()
        .timeout_connect(PAGE_TIMEOUT)
        .timeout_read(PAGE_TIMEOUT)
        .build()
        .get(url)
        .set("User-Agent", "Mozilla/5.0")
        .call();
    match answer {
        // A site may refuse us and still talk to yt-dlp.
        Ok(answer) | Err(ureq::Error::Status(_, answer)) => answer.content_type() == "text/html",
        Err(error) => {
            log::warning("download", format!("{url} does not answer: {error}"));
            false
        }
    }
}

/// 16 hex digits nobody can guess.
fn token() -> String {
    format!("{:016x}", RandomState::new().build_hasher().finish())
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PlannedPart {
    /// yt-dlp's name for it.
    format: String,
    ending: String,
    total: Option<u64>,
    estimate: Option<u64>,
    lang: Option<String>,
}

/// What of a video is fetched.
#[derive(Debug, PartialEq, Eq)]
struct Plan {
    title: Option<String>,
    /// The first is the main one, the others are further sound.
    parts: Vec<PlannedPart>,
    has_video: bool,
    /// Lines of the picture, and all there are to choose from.
    height: Option<u32>,
    heights: Vec<u32>,
    main_has_audio: bool,
    /// Whether the address will mean the same video next time.
    keep: bool,
}

fn word<'a>(format: &'a Value, key: &str) -> Option<&'a str> {
    format.get(key).and_then(Value::as_str)
}

/// Whether a format has the codec: `None` if the site did not say.
fn has(format: &Value, key: &str) -> Option<bool> {
    word(format, key).map(|codec| codec != "none")
}

fn planned(format: &Value) -> Option<PlannedPart> {
    let bytes = |key: &str| {
        format
            .get(key)
            .and_then(Value::as_f64)
            .filter(|size| *size > 0.0)
            .map(|size| size as u64)
    };
    // Put together from many pieces, a file does not grow by its known length.
    let direct = matches!(word(format, "protocol"), Some("http" | "https"));
    Some(PlannedPart {
        format: word(format, "format_id")?.to_string(),
        ending: word(format, "ext")
            .filter(|ext| ext.chars().all(|c| c.is_ascii_alphanumeric()))
            .unwrap_or("bin")
            .to_string(),
        total: bytes("filesize").filter(|_| direct),
        estimate: bytes("filesize").or_else(|| bytes("filesize_approx")),
        lang: word(format, "language").map(str::to_string),
    })
}

/// Of formats of the same worth, listed from worst to best, the one whose
/// length is known: it can be played while it is fetched.
fn best<'a>(formats: &[&'a Value]) -> Option<&'a Value> {
    let known = |format: &&&Value| planned(format).is_some_and(|part| part.total.is_some());
    formats
        .iter()
        .rev()
        .find(known)
        .or_else(|| formats.last())
        .copied()
}

/// Lines of a picture, the way sites count them: of an upright one the
/// shorter side.
fn lines(format: &Value) -> Option<u32> {
    let side = |key: &str| {
        format
            .get(key)
            .and_then(Value::as_u64)
            .and_then(|side| u32::try_from(side).ok())
            .filter(|side| *side > 0)
    };
    let height = side("height")?;
    Some(side("width").map_or(height, |width| width.min(height)))
}

/// The best of `heights` within `limit`, or the smallest if all are larger.
fn chosen_height(heights: &[u32], limit: Option<u32>) -> Option<u32> {
    heights
        .iter()
        .filter(|height| limit.is_none_or(|limit| **height <= limit))
        .max()
        .or_else(|| heights.iter().min())
        .copied()
}

fn heights_of(formats: &[&Value]) -> Vec<u32> {
    let heights: BTreeSet<u32> = formats.iter().filter_map(|format| lines(format)).collect();
    heights.into_iter().collect()
}

fn best_picture<'a>(formats: &[&'a Value], limit: Option<u32>) -> Option<&'a Value> {
    let height = chosen_height(&heights_of(formats), limit);
    let mut same: Vec<&Value> = formats
        .iter()
        .filter(|format| height.is_none() || lines(format) == height)
        .copied()
        .collect();
    let mut prefer = |wanted: &dyn Fn(&Value) -> bool| {
        if same.iter().any(|format| wanted(format)) {
            same.retain(|format| wanted(format));
        }
    };
    // Few screens show more than the usual range of brightness, and browsers
    // turn it into dull colours.
    prefer(&|format| word(format, "dynamic_range").is_none_or(|range| range == "SDR"));
    // Every browser and nearly every graphics chip knows H.264.
    prefer(&|format| word(format, "vcodec").is_some_and(|codec| codec.starts_with("avc1")));
    best(&same)
}

/// The formats with at most `limit` kbit/s of sound. If all have more, the one
/// with the least. A format that does not say counts as within.
fn within<'a>(formats: &[&'a Value], limit: Option<u32>) -> Vec<&'a Value> {
    let Some(limit) = limit else {
        return formats.to_vec();
    };
    let rate = |format: &Value| {
        ["abr", "tbr"]
            .iter()
            .find_map(|key| format.get(key).and_then(Value::as_f64))
            .unwrap_or(0.0)
    };
    // Sites say 129.5 for what they call 128.
    let most = f64::from(limit) * 1.1;
    let fitting: Vec<&Value> = formats
        .iter()
        .filter(|format| rate(format) <= most)
        .copied()
        .collect();
    if fitting.is_empty() {
        let least = formats.iter().min_by(|a, b| rate(a).total_cmp(&rate(b)));
        return least.copied().into_iter().collect();
    }
    fitting
}

/// The best sound of each language, the original first.
fn languages<'a>(formats: &[&'a Value], limit: Option<u32>) -> Vec<&'a Value> {
    let mut groups: Vec<(Option<&str>, Vec<&Value>)> = Vec::new();
    // From best to worst, so that the language the site prefers comes first.
    for format in formats.iter().rev() {
        let lang = word(format, "language");
        match groups.iter_mut().find(|(known, _)| *known == lang) {
            Some((_, group)) => group.insert(0, format),
            None => groups.push((lang, vec![format])),
        }
    }
    // Without a language beside others with one: the same sound once more.
    if groups.iter().any(|(lang, _)| lang.is_some()) {
        groups.retain(|(lang, _)| lang.is_some());
    }
    let mut picked: Vec<&Value> = groups
        .iter()
        .filter_map(|(_, group)| best(&within(group, limit)))
        .collect();
    if picked.len() > MAX_LANGUAGES {
        // The app's own languages before the many that are translated by machine.
        picked[1..].sort_by_key(|format| {
            let lang = word(format, "language").unwrap_or_default();
            !(lang.starts_with("de") || lang.starts_with("en"))
        });
        picked.truncate(MAX_LANGUAGES);
    }
    picked
}

impl Plan {
    /// Chooses from what yt-dlp tells about a video. `None` for what has no
    /// end yet or cannot be fetched as files. `limit`: see `max_height`,
    /// `max_sound`: see there.
    fn of(info: &Value, limit: Option<u32>, max_sound: Option<u32>) -> Option<Self> {
        let live = word(info, "live_status")
            .is_some_and(|status| matches!(status, "is_live" | "is_upcoming" | "post_live"));
        if live || info.get("is_live").and_then(Value::as_bool) == Some(true) {
            return None;
        }
        // A radio station looks to yt-dlp like a file, only without a length and
        // a size. Fetched, it would fill the disk for as long as it sends.
        let known = |entry: &Value| {
            ["duration", "filesize", "filesize_approx"]
                .iter()
                .any(|key| entry.get(key).is_some_and(Value::is_number))
        };
        let formats = info.get("formats").and_then(Value::as_array);
        if info.get("direct").and_then(Value::as_bool) == Some(true)
            && !known(info)
            && !formats.is_some_and(|formats| formats.iter().any(known))
        {
            return None;
        }
        let usable: Vec<&Value> = info
            .get("formats")?
            .as_array()?
            .iter()
            .filter(|format| format.get("has_drm").and_then(Value::as_bool) != Some(true))
            // The same with the loudness evened out.
            .filter(|format| word(format, "format_id").is_some_and(|id| !id.ends_with("-drc")))
            .collect();
        let pick = |video: Option<bool>, audio: Option<bool>| -> Vec<&Value> {
            usable
                .iter()
                .filter(|format| has(format, "vcodec") == video && has(format, "acodec") == audio)
                .copied()
                .collect()
        };
        let pictures = pick(Some(true), Some(false));
        let sounds = pick(Some(false), Some(true));
        // Sites that do not say what is inside mean picture and sound in one.
        let both: Vec<&Value> = usable
            .iter()
            .filter(|format| {
                has(format, "vcodec") != Some(false) && has(format, "acodec") != Some(false)
            })
            .copied()
            .collect();
        let mut heights = Vec::new();
        let (main, further, has_video, main_has_audio) =
            if let (Some(picture), false) = (best_picture(&pictures, limit), sounds.is_empty()) {
                heights = heights_of(&pictures);
                (picture, languages(&sounds, max_sound), true, false)
            } else if let Some(one) = best_picture(&both, limit) {
                heights = heights_of(&both);
                (one, Vec::new(), true, true)
            } else {
                let mut sounds = languages(&sounds, max_sound);
                if sounds.is_empty() {
                    return None;
                }
                (sounds.remove(0), sounds, false, true)
            };
        let height = lines(main).filter(|_| has_video);
        let parts = std::iter::once(main)
            .chain(further)
            .map(planned)
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            title: word(info, "title")
                .map(str::trim)
                .filter(|title| !title.is_empty())
                .map(str::to_string),
            parts,
            has_video,
            height,
            heights,
            main_has_audio,
            keep: true,
        })
    }

    fn describe(&self) -> String {
        let parts: Vec<String> = self
            .parts
            .iter()
            .map(|part| {
                let size = part.estimate.map_or("? MB".to_string(), |size| {
                    format!("{} MB", size / 1_000_000)
                });
                let lang = part.lang.as_deref().unwrap_or("-");
                format!("{} ({}, {size}, {lang})", part.format, part.ending)
            })
            .collect();
        parts.join(", ")
    }

    fn download(&self, url: &str, folder: &Path) -> Download {
        let mut parts = self.parts.iter().enumerate().map(|(index, part)| {
            Arc::new(Part {
                path: folder.join(format!("{index}.{}", part.ending)),
                total: part.total,
                estimate: part.estimate,
                growth: Growth::default(),
                token: token(),
                lang: part.lang.clone(),
            })
        });
        Download {
            url: url.to_string(),
            title: self.title.clone(),
            has_video: self.has_video,
            height: self.height,
            heights: Some(self.heights.clone()),
            main_has_audio: self.main_has_audio,
            main: parts.next().unwrap_or_else(|| {
                // `of` never plans without a part.
                Arc::new(kept_part(folder, "0.bin", None))
            }),
            audio: parts.collect(),
        }
    }
}

fn kept_part(folder: &Path, name: &str, lang: Option<String>) -> Part {
    Part {
        path: folder.join(name),
        total: None,
        estimate: None,
        growth: Growth::finished(),
        token: token(),
        lang,
    }
}

fn read_manifest(folder: &Path) -> Option<Download> {
    let manifest: Manifest = serde_json::from_slice(&fs::read(folder.join(MANIFEST)).ok()?).ok()?;
    let part = |name: &str, lang: Option<String>| {
        // Only files of this folder.
        (Path::new(name).file_name()?.to_str()? == name && folder.join(name).is_file())
            .then(|| Arc::new(kept_part(folder, name, lang)))
    };
    Some(Download {
        url: manifest.url,
        title: manifest.title,
        has_video: manifest.has_video,
        height: manifest.height,
        heights: manifest.heights,
        main_has_audio: manifest.main_has_audio,
        main: part(&manifest.main, None)?,
        audio: manifest
            .audio
            .into_iter()
            .map(|(name, lang)| part(&name, lang))
            .collect::<Option<_>>()?,
    })
}

fn write_manifest(folder: &Path, download: &Download) -> std::io::Result<()> {
    let name = |part: &Part| {
        part.path
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
    };
    let manifest = Manifest {
        url: download.url.clone(),
        title: download.title.clone(),
        has_video: download.has_video,
        height: download.height,
        heights: download.heights.clone(),
        main_has_audio: download.main_has_audio,
        main: name(&download.main),
        audio: download
            .audio
            .iter()
            .map(|part| (name(part), part.lang.clone()))
            .collect(),
    };
    let _ = fs::remove_file(folder.join(INFO));
    let temporary = folder.join(format!("{MANIFEST}.{}", token()));
    fs::write(&temporary, serde_json::to_vec(&manifest)?)?;
    fs::rename(temporary, folder.join(MANIFEST))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const LIMIT: Option<u32> = Some(DEFAULT_MAX_HEIGHT);

    fn picture(id: &str, codec: &str, height: i64) -> Value {
        json!({"format_id": id, "ext": "mp4", "vcodec": codec, "acodec": "none",
            "height": height, "protocol": "https", "filesize": 1000})
    }

    fn sound(id: &str, lang: Option<&str>) -> Value {
        json!({"format_id": id, "ext": "m4a", "vcodec": "none", "acodec": "mp4a.40.2",
            "language": lang, "protocol": "https", "filesize": 100})
    }

    fn formats(plan: &Plan) -> Vec<&str> {
        plan.parts.iter().map(|part| part.format.as_str()).collect()
    }

    #[test]
    fn the_videos_of_a_playlist_are_listed_and_a_single_video_is_none() {
        let list = serde_json::json!({"_type": "playlist", "entries": [
            {"url": "https://site.example/watch?v=a"},
            {"id": "b", "webpage_url": "https://site.example/watch?v=b"},
            {"url": "b-only-an-id"},
            {"url": "https://site.example/watch?v=c"},
        ]});
        assert_eq!(
            playlist_entries(&list, 10),
            [
                "https://site.example/watch?v=a",
                "https://site.example/watch?v=b",
                "https://site.example/watch?v=c"
            ]
        );
        assert_eq!(playlist_entries(&list, 2).len(), 2);
        let single = serde_json::json!({"id": "a", "title": "x"});
        assert!(playlist_entries(&single, 10).is_empty());
    }

    #[test]
    fn a_video_with_one_language_is_one_picture_and_one_sound() {
        let info = json!({"live_status": "not_live", "formats": [
            {"format_id": "sb0", "ext": "mhtml", "vcodec": "none", "acodec": "none"},
            {"format_id": "233", "ext": "mp4", "vcodec": "none", "acodec": null},
            sound("139", Some("en")), sound("140-drc", Some("en")), sound("140", Some("en")),
            {"format_id": "18", "ext": "mp4", "vcodec": "avc1", "acodec": "mp4a", "height": 360},
            picture("136", "avc1.4D", 720), picture("299", "avc1.64", 1080),
            // The same without a length: it could only be played once it is whole.
            {"format_id": "312", "ext": "mp4", "vcodec": "avc1.64", "acodec": "none",
                "height": 1080, "protocol": "m3u8_native"},
            picture("399", "av01", 1080), picture("401", "av01", 2160),
        ]});
        let plan = Plan::of(&info, LIMIT, None).unwrap();
        assert_eq!(formats(&plan), ["299", "140"]);
        assert!(plan.has_video && !plan.main_has_audio);
        assert_eq!(plan.parts[0].total, Some(1000));
    }

    #[test]
    fn the_picture_is_as_large_as_asked_for() {
        let info = json!({"formats": [
            sound("140", None), picture("136", "avc1", 720), picture("299", "avc1", 1080),
            picture("401", "av01", 2160),
            {"format_id": "701", "ext": "mp4", "vcodec": "av01", "acodec": "none", "height": 2160,
                "protocol": "https", "filesize": 1000, "dynamic_range": "HDR10"},
        ]});
        let pick = |limit| {
            let plan = Plan::of(&info, limit, None).unwrap();
            (plan.parts[0].format.clone(), plan.height)
        };
        assert_eq!(pick(None), ("401".to_string(), Some(2160)));
        assert_eq!(pick(Some(1440)), ("299".to_string(), Some(1080)));
        assert_eq!(pick(Some(720)), ("136".to_string(), Some(720)));
        // Smaller than there is: then the smallest.
        assert_eq!(pick(Some(360)), ("136".to_string(), Some(720)));

        let download = Plan::of(&info, LIMIT, None)
            .unwrap()
            .download("https://x/", Path::new("/c"));
        assert_eq!(download.heights.as_deref(), Some(&[720, 1080, 2160][..]));
        // What would give the same picture is not fetched again.
        assert!(download.fits(LIMIT) && download.fits(Some(1440)));
        assert!(!download.fits(None) && !download.fits(Some(720)));
        // An upright picture is named by its shorter side.
        assert_eq!(lines(&json!({"width": 1080, "height": 1920})), Some(1080));
    }

    #[test]
    fn each_language_is_fetched_once_and_the_original_first() {
        let mut list = vec![picture("136", "avc1", 720)];
        for lang in ["fr", "it", "es", "pl", "ja", "ko", "pt", "hi", "de-DE"] {
            list.push(sound(&format!("139-{lang}"), Some(lang)));
            list.push(sound(&format!("140-{lang}"), Some(lang)));
        }
        list.push(sound("140-en", Some("en")));
        let plan = Plan::of(&json!({ "formats": list }), LIMIT, None).unwrap();
        assert_eq!(plan.parts.len(), 1 + MAX_LANGUAGES);
        assert_eq!(formats(&plan)[..3], ["136", "140-en", "140-de-DE"]);
        assert!(
            !formats(&plan)
                .iter()
                .any(|format| format.starts_with("139"))
        );
    }

    #[test]
    fn sound_alone_and_picture_with_sound_are_one_file() {
        let plan = Plan::of(&json!({"formats": [sound("mp3", None)]}), LIMIT, None).unwrap();
        assert!(!plan.has_video && plan.main_has_audio);
        let one = json!({"formats": [{"format_id": "0", "ext": "mp4", "protocol": "https"}]});
        let plan = Plan::of(&one, LIMIT, None).unwrap();
        assert!(plan.has_video && plan.main_has_audio && plan.parts.len() == 1);
        assert_eq!(plan.parts[0].total, None);
    }

    #[test]
    fn sound_stays_within_the_limit_or_takes_the_least_there_is() {
        let of = |id: &str, rate: f64| {
            let mut format = sound(id, None);
            format["abr"] = json!(rate);
            format
        };
        let info = json!({"formats": [of("low", 48.0), of("middle", 129.5), of("high", 251.0)]});
        for (limit, wanted) in [
            (None, "high"),
            (Some(128), "middle"),
            (Some(64), "low"),
            (Some(32), "low"),
        ] {
            let plan = Plan::of(&info, LIMIT, limit).unwrap();
            assert_eq!(plan.parts[0].format, wanted, "{limit:?}");
        }
    }

    #[test]
    fn what_is_live_is_left_to_mpv() {
        let list = json!([sound("140", None)]);
        for info in [
            json!({"is_live": true, "formats": list}),
            json!({"live_status": "post_live", "formats": list}),
            json!({"formats": []}),
            // A radio station: an address of sound without a length.
            json!({"direct": true, "duration": null, "formats": [
                {"format_id": "mpeg", "ext": "mp3", "vcodec": "none", "acodec": "mp3", "protocol": "https"}
            ]}),
        ] {
            assert_eq!(Plan::of(&info, LIMIT, None), None);
        }
        let file = json!({"direct": true, "duration": 12.5, "formats": list});
        assert!(Plan::of(&file, LIMIT, None).is_some());
    }

    #[test]
    fn tracks_are_found_in_their_files() {
        let plan = Plan::of(
            &json!({"formats": [
                picture("136", "avc1", 720), sound("b", Some("de")), sound("a", Some("en"))
            ]}),
            LIMIT,
            None,
        )
        .unwrap();
        let download = plan.download("https://x/", Path::new("/c"));
        let name = |track| {
            download
                .sound(track)
                .map(|(part, inner)| (part.path().display().to_string(), inner))
        };
        assert_eq!(name(1), Some(("/c/1.m4a".to_string(), 1)));
        assert_eq!(name(2), Some(("/c/2.m4a".to_string(), 1)));
        assert_eq!((name(0), name(3)), (None, None));
        // Only the main output needs the picture's file.
        assert_eq!(download.files(true).0.path(), Path::new("/c/0.mp4"));
        assert_eq!(download.files(false).0.path(), Path::new("/c/1.m4a"));
        assert_eq!(download.files(false).1.len(), 1);
    }

    #[test]
    fn a_file_begins_at_once_only_if_its_table_comes_first() {
        let boxes = |names: &[&[u8; 4]]| -> Vec<u8> {
            names
                .iter()
                .flat_map(|name| [&[0, 0, 0, 12], &name[..], b"1234"].concat())
                .collect()
        };
        assert!(can_begin(&boxes(&[b"ftyp", b"moov", b"mdat"])));
        assert!(!can_begin(&boxes(&[b"ftyp", b"mdat", b"moov"])));
        assert!(can_begin(&[0x1a, 0x45, 0xdf, 0xa3, 0, 0]));
        assert!(!can_begin(b"") && !can_begin(&[0; 32]));
    }

    #[test]
    fn the_reason_is_taken_from_what_yt_dlp_prints() {
        let said = "WARNING: something\nERROR: [youtube] abc: Sign in to confirm you're not a bot. Use --cookies-from-browser or --cookies\n";
        assert_eq!(
            reason(said),
            "[youtube] abc: Sign in to confirm you're not a bot"
        );
        assert_eq!(reason(""), "yt-dlp gave no answer in time");
        // The error alone would not say what is missing on this computer.
        let said = "WARNING: [youtube] abc: n challenge solving failed: Some formats may be missing.\nWARNING: Only images are available for download.\nERROR: [youtube] abc: Requested format is not available. Use --list-formats for a list\n";
        assert!(matches!(
            crate::ytdl::failed(reason(said)),
            AppError::NeedsJavaScript(_)
        ));
    }

    #[test]
    fn the_cache_keeps_what_was_used_last() {
        let dir =
            std::env::temp_dir().join(format!("audio-sync-route-prune-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let day = Duration::from_secs(24 * 60 * 60);
        let age = |name: &str, days: u32| {
            let folder = dir.join(name);
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("0.mp4"), b"x").unwrap();
            let download = Download {
                url: format!("https://x/{name}"),
                title: None,
                has_video: false,
                height: None,
                heights: None,
                main: Arc::new(kept_part(&folder, "0.mp4", None)),
                main_has_audio: true,
                audio: Vec::new(),
            };
            write_manifest(&folder, &download).unwrap();
            fs::File::options()
                .append(true)
                .open(folder.join(MANIFEST))
                .unwrap()
                .set_modified(SystemTime::now() - day * days)
                .unwrap();
        };
        age("expired", 8);
        age("oldest", 6);
        for number in 0..DEFAULT_KEPT {
            age(&format!("new{number}"), 1);
        }
        let downloads = Downloads::default();
        downloads.set_dir(dir.clone());
        assert!(!dir.join("expired").exists() && !dir.join("oldest").exists());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), DEFAULT_KEPT);

        downloads.set_kept(DEFAULT_KEPT - 1);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), DEFAULT_KEPT - 1);
        downloads.set_kept(DEFAULT_KEPT);

        // What is in use stays; used again it is young.
        let last = format!("new{}", DEFAULT_KEPT - 1);
        let held = downloads
            .obtain(&format!("https://x/{last}"), None)
            .unwrap()
            .unwrap();
        let used = fs::metadata(dir.join(&last).join(MANIFEST)).unwrap();
        assert!(used.modified().unwrap().elapsed().unwrap() < day / 2);
        downloads.set_kept(0);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        drop(held);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn whole_videos_are_found_again_and_the_rest_is_removed() {
        let dir =
            std::env::temp_dir().join(format!("audio-sync-route-kept-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let folder = dir.join("whole");
        fs::create_dir_all(&folder).unwrap();
        fs::create_dir_all(dir.join("broken")).unwrap();
        fs::write(dir.join("broken").join("0.mp4.part"), b"x").unwrap();
        fs::write(folder.join("0.mp4"), b"x").unwrap();
        fs::write(folder.join("1.m4a"), b"y").unwrap();
        let download = Download {
            url: "https://x/watch".to_string(),
            title: Some("Film".to_string()),
            has_video: true,
            height: Some(1080),
            heights: Some(vec![720, 1080]),
            main: Arc::new(kept_part(&folder, "0.mp4", None)),
            main_has_audio: false,
            audio: vec![Arc::new(kept_part(
                &folder,
                "1.m4a",
                Some("en".to_string()),
            ))],
        };
        write_manifest(&folder, &download).unwrap();
        let downloads = Downloads::default();
        downloads.set_dir(dir.clone());
        // Nobody asks the site: it is there.
        let found = downloads
            .obtain("https://x/watch", Some("yt-dlp-is-not-needed-here".into()))
            .unwrap()
            .unwrap();
        assert_eq!(found.title.as_deref(), Some("Film"));
        assert_eq!(found.sound(1).unwrap().0.lang.as_deref(), Some("en"));
        assert_eq!(downloads.state(), None);
        assert!(!dir.join("broken").exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}
