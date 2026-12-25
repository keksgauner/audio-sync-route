//! What happened, for the user to read in the settings and to export.
//!
//! The newest entries are kept in memory for the window. All of them go into
//! a file as well, so that an export after a crash still tells what led to it.
//! An exported log is made to be passed on: addresses lose their credentials
//! and queries, and the user's own folder is written as `~`.

use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

/// Entries kept in memory.
const MAX_ENTRIES: usize = 1000;
/// The file is put aside when it gets larger than this, in bytes.
const MAX_FILE: u64 = 2 * 1024 * 1024;
/// Longest text of one entry, in characters.
const MAX_TEXT: usize = 2000;
const FILE_NAME: &str = "app.log";
const OLD_NAME: &str = "app.old.log";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    Info,
    Warning,
    Error,
}

impl Level {
    fn name(self) -> &'static str {
        match self {
            Self::Info => "INFO ",
            Self::Warning => "WARN ",
            Self::Error => "ERROR",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// Counts up; tells the window what it has already.
    pub id: u64,
    /// Milliseconds since 1970.
    pub time: u64,
    pub level: Level,
    /// Which part of the app it is about, e.g. `mpv 1` or `yt-dlp`.
    pub area: String,
    pub text: String,
}

#[derive(Default)]
struct Store {
    entries: VecDeque<Entry>,
    next: u64,
    dir: Option<PathBuf>,
    file: Option<File>,
    written: u64,
}

static STORE: Mutex<Option<Store>> = Mutex::new(None);

fn store() -> MutexGuard<'static, Option<Store>> {
    STORE.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn info(area: &str, text: impl AsRef<str>) {
    add(Level::Info, area, text.as_ref());
}

pub fn warning(area: &str, text: impl AsRef<str>) {
    add(Level::Warning, area, text.as_ref());
}

pub fn error(area: &str, text: impl AsRef<str>) {
    add(Level::Error, area, text.as_ref());
}

pub fn add(level: Level, area: &str, text: &str) {
    let text = clean(text, home().as_deref());
    if text.is_empty() {
        return;
    }
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(0));
    let mut guard = store();
    let store = guard.get_or_insert_with(Store::default);
    // The same trouble over and over must not push out what led to it.
    if store
        .entries
        .iter()
        .rev()
        .take(4)
        .any(|entry| entry.area == area && entry.text == text && time < entry.time + 10_000)
    {
        return;
    }
    store.next += 1;
    let entry = Entry {
        id: store.next,
        time,
        level,
        area: area.to_string(),
        text,
    };
    store.write(&line(&entry));
    store.entries.push_back(entry);
    if store.entries.len() > MAX_ENTRIES {
        store.entries.pop_front();
    }
}

impl Store {
    /// A log that cannot be written is no reason to disturb playback.
    fn write(&mut self, line: &str) {
        if self.written > MAX_FILE
            && let Some(dir) = self.dir.clone()
        {
            self.file = None;
            let _ = fs::rename(dir.join(FILE_NAME), dir.join(OLD_NAME));
            self.open(&dir);
        }
        if let Some(file) = &mut self.file
            && writeln!(file, "{line}").is_ok()
        {
            self.written += line.len() as u64 + 1;
        }
    }

    fn open(&mut self, dir: &Path) {
        self.file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join(FILE_NAME))
            .ok();
        self.written = self
            .file
            .as_ref()
            .and_then(|file| file.metadata().ok())
            .map_or(0, |metadata| metadata.len());
    }
}

/// Where the log's files are kept. What was noted before goes into them now.
pub fn set_dir(dir: &Path) {
    if fs::create_dir_all(dir).is_err() {
        return;
    }
    let mut guard = store();
    let store = guard.get_or_insert_with(Store::default);
    store.dir = Some(dir.to_path_buf());
    store.open(dir);
    let lines: Vec<String> = store.entries.iter().map(line).collect();
    for line in lines {
        store.write(&line);
    }
}

/// The entries after the one with the number `after`, oldest first.
pub fn since(after: u64) -> Vec<Entry> {
    store().as_ref().map_or_else(Vec::new, |store| {
        store
            .entries
            .iter()
            .filter(|entry| entry.id > after)
            .cloned()
            .collect()
    })
}

/// Everything there is as text, earlier sessions included, below `head`.
pub fn export(head: &str) -> String {
    let guard = store();
    let mut text = format!("{}\n\n", clean(head, home().as_deref()));
    let Some(store) = guard.as_ref() else {
        return text;
    };
    if let (Some(dir), true) = (&store.dir, store.file.is_some()) {
        for name in [OLD_NAME, FILE_NAME] {
            if let Ok(bytes) = fs::read(dir.join(name)) {
                text.push_str(&String::from_utf8_lossy(&bytes));
            }
        }
    } else {
        for entry in &store.entries {
            text.push_str(&line(entry));
            text.push('\n');
        }
    }
    text
}

fn line(entry: &Entry) -> String {
    format!(
        "{} {} [{}] {}",
        utc(entry.time),
        entry.level.name(),
        entry.area,
        entry.text.replace('\n', "\n    ")
    )
}

/// `2026-12-25 16:36:21.123Z` for milliseconds since 1970.
fn utc(time: u64) -> String {
    let (seconds, ms) = (time / 1000, time % 1000);
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    // Counted from 1 March of the year 0, leap days come last in a year.
    let days = days + 719_468;
    let era = days / 146_097;
    let day = days % 146_097;
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let of_year = day - (365 * year + year / 4 - year / 100);
    let shifted = (5 * of_year + 2) / 153;
    let date = of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    let year = year + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{date:02} {:02}:{:02}:{:02}.{ms:03}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

fn home() -> Option<String> {
    let name = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var(name).ok().filter(|home| home.len() > 3)
}

/// Takes out of a text what should not be passed on, and shortens it.
fn clean(text: &str, home: Option<&str>) -> String {
    let text = home.map_or_else(|| text.to_string(), |home| text.replace(home, "~"));
    let mut out = String::with_capacity(text.len());
    let mut rest = text.trim();
    while let Some(at) = rest.find("://") {
        let (before, address) = rest.split_at(at + 3);
        out.push_str(before);
        let end = address
            .find(|c: char| c.is_whitespace() || c.is_control() || "\"'<>“”„".contains(c))
            .unwrap_or(address.len());
        out.push_str(&clean_address(&address[..end]));
        rest = &address[end..];
    }
    out.push_str(rest);
    if out.chars().count() > MAX_TEXT {
        out = out.chars().take(MAX_TEXT).collect();
        out.push('…');
    }
    out
}

/// An address behind its `://`, without credentials. Of the query only what
/// names a video stays; the rest can hold keys.
fn clean_address(address: &str) -> String {
    let (place, query) = match address.split_once(['?', '#']) {
        Some((place, query)) => (place, Some(query)),
        None => (address, None),
    };
    let (authority, path) = place
        .find('/')
        .map_or((place, ""), |slash| place.split_at(slash));
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let mut clean = format!("{host}{path}");
    if let Some(query) = query {
        let kept: Vec<&str> = query
            .split('&')
            .filter(|pair| pair.starts_with("v=") || pair.starts_with("list="))
            .collect();
        clean.push('?');
        clean.push_str(&kept.join("&"));
        if kept.len() < query.split('&').count() {
            clean.push('…');
        }
    }
    clean
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_readable() {
        assert_eq!(utc(0), "1970-01-01 00:00:00.000Z");
        assert_eq!(utc(951_782_400_000), "2000-02-29 00:00:00.000Z");
        assert_eq!(utc(1_798_216_581_123), "2026-12-25 16:36:21.123Z");
        assert_eq!(utc(1_798_761_600_000), "2027-01-01 00:00:00.000Z");
    }

    #[test]
    fn a_log_can_be_passed_on() {
        assert_eq!(
            clean(
                "failed: 'https://me:secret@cdn.example.org/a/b.m3u8?token=x&sig=y' gone",
                None
            ),
            "failed: 'https://cdn.example.org/a/b.m3u8?…' gone"
        );
        assert_eq!(
            clean(
                "https://www.youtube.com/watch?v=abc&t=3 and http://a/b",
                None
            ),
            "https://www.youtube.com/watch?v=abc… and http://a/b"
        );
        assert_eq!(clean("/home/me/film.mkv", Some("/home/me")), "~/film.mkv");
        assert_eq!(
            clean(&"ä".repeat(MAX_TEXT + 9), None).chars().count(),
            MAX_TEXT + 1
        );
    }

    #[test]
    fn entries_are_kept_written_and_exported() {
        let dir = std::env::temp_dir().join(format!("audio-sync-route-log-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        info("log-test", "before there is a folder");
        set_dir(&dir);
        error("log-test", "one\ntwo");
        // Repeated at once, it is noted a single time.
        error("log-test", "one\ntwo");
        let own: Vec<Entry> = since(0)
            .into_iter()
            .filter(|entry| entry.area == "log-test")
            .collect();
        assert_eq!(own.len(), 2);
        assert_eq!(own[1].level, Level::Error);
        assert!(since(own[1].id).iter().all(|entry| entry.id > own[1].id));
        let text = export("Version 1");
        assert!(text.starts_with("Version 1\n\n"));
        assert!(text.contains("[log-test] before there is a folder"));
        assert!(text.contains("ERROR [log-test] one\n    two"));
        fs::remove_dir_all(&dir).unwrap();
    }
}
