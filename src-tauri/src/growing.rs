//! Files that are handed out while they are still being written.
//!
//! What the app downloads or decodes is needed right away, not only once it
//! is whole. A reader that gets to the end of what is there waits for more, so
//! whoever reads sees one file of the full length from the start.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::thread;
use std::time::Duration;

// 0, the start: it is being written.
const DONE: u8 = 1;
const FAILED: u8 = 2;

/// How often a reader looks whether there is more.
const LOOK: Duration = Duration::from_millis(40);

/// How far the writing of one file is, shared by its writer and its readers.
#[derive(Debug, Clone, Default)]
pub struct Growth(Arc<AtomicU8>);

impl Growth {
    pub fn finished() -> Self {
        let growth = Self::default();
        growth.finish(true);
        growth
    }

    /// Nothing more is written: the file is whole, or it never will be.
    pub fn finish(&self, whole: bool) {
        self.0
            .store(if whole { DONE } else { FAILED }, Ordering::Release);
    }

    pub fn is_done(&self) -> bool {
        self.0.load(Ordering::Acquire) == DONE
    }

    pub fn is_failed(&self) -> bool {
        self.0.load(Ordering::Acquire) == FAILED
    }
}

/// A file to send, whole or still growing, with an optional start of the app's own.
#[derive(Debug)]
pub struct Content {
    file: File,
    growth: Growth,
    /// Comes before the file's own bytes.
    head: Vec<u8>,
    /// Length of everything, `head` included, as it will be in the end.
    total: u64,
    /// A file that ends up shorter than announced is filled up with zeros:
    /// silence, for raw sound. Without this the reader fails there.
    pad: bool,
}

impl Content {
    /// A file that is whole.
    pub fn whole(file: File) -> io::Result<Self> {
        let total = file.metadata()?.len();
        Ok(Self {
            file,
            growth: Growth::finished(),
            head: Vec::new(),
            total,
            pad: false,
        })
    }

    /// A file that will have `total` bytes once `growth` is done.
    pub fn growing(file: File, growth: Growth, total: u64) -> Self {
        Self {
            file,
            growth,
            head: Vec::new(),
            total,
            pad: false,
        }
    }

    /// Raw sound of `total` bytes with `head` before it.
    pub fn sound(file: File, growth: Growth, head: Vec<u8>, total: u64) -> Self {
        Self {
            total: total + head.len() as u64,
            file,
            growth,
            head,
            pad: true,
        }
    }

    pub fn total(&self) -> u64 {
        self.total
    }

    /// Everything from `start` on, waiting for what is not there yet.
    pub fn read_from(self, start: u64) -> GrowingReader {
        GrowingReader {
            content: self,
            position: start,
        }
    }
}

pub struct GrowingReader {
    content: Content,
    position: u64,
}

impl Read for GrowingReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let content = &mut self.content;
        let left = content.total.saturating_sub(self.position);
        let wanted = buffer
            .len()
            .min(usize::try_from(left).unwrap_or(usize::MAX));
        if wanted == 0 {
            return Ok(0);
        }
        let head = content.head.len() as u64;
        if self.position < head {
            let from = &content.head[self.position as usize..];
            let count = from.len().min(wanted);
            buffer[..count].copy_from_slice(&from[..count]);
            self.position += count as u64;
            return Ok(count);
        }
        loop {
            // Asked before reading: what was written until then is seen below.
            let (done, failed) = (content.growth.is_done(), content.growth.is_failed());
            content.file.seek(SeekFrom::Start(self.position - head))?;
            let count = content.file.read(&mut buffer[..wanted])?;
            if count > 0 {
                self.position += count as u64;
                return Ok(count);
            }
            if done && content.pad {
                buffer[..wanted].fill(0);
                self.position += wanted as u64;
                return Ok(wanted);
            }
            if done || failed {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            thread::sleep(LOOK);
        }
    }
}

/// Where a downloader keeps `path` until it is whole.
pub fn part_of(path: &Path) -> PathBuf {
    let mut part = path.to_path_buf().into_os_string();
    part.push(".part");
    part.into()
}

/// Opens `path`, or what there is of it so far.
pub fn open(path: &Path) -> io::Result<File> {
    File::open(path)
        .or_else(|_| File::open(part_of(path)))
        // Renamed between the two looks.
        .or_else(|_| File::open(path))
}

/// How much of `path` is there, in bytes.
pub fn length(path: &Path) -> u64 {
    open(path)
        .and_then(|file| file.metadata())
        .map_or(0, |metadata| metadata.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;

    fn scratch(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "audio-sync-route-grow-{}-{name}",
            std::process::id()
        ))
    }

    #[test]
    fn a_reader_waits_for_what_is_not_written_yet() {
        let path = scratch("wait");
        let mut file = File::create(part_of(&path)).unwrap();
        file.write_all(b"abc").unwrap();
        let growth = Growth::default();
        let content = Content::growing(open(&path).unwrap(), growth.clone(), 6);
        let writer = thread::spawn({
            let path = path.clone();
            move || {
                thread::sleep(Duration::from_millis(120));
                file.write_all(b"def").unwrap();
                // A finished download gets its real name.
                fs::rename(part_of(&path), &path).unwrap();
                growth.finish(true);
            }
        });
        let mut read = String::new();
        content.read_from(1).read_to_string(&mut read).unwrap();
        assert_eq!(read, "bcdef");
        writer.join().unwrap();
        assert_eq!(length(&path), 6);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn sound_has_its_head_and_is_filled_up_with_silence() {
        let path = scratch("sound");
        fs::write(&path, b"xy").unwrap();
        let sound = || {
            Content::sound(
                open(&path).unwrap(),
                Growth::finished(),
                b"HEAD".to_vec(),
                4,
            )
        };
        assert_eq!(sound().total(), 8);
        let mut read = Vec::new();
        sound().read_from(0).read_to_end(&mut read).unwrap();
        assert_eq!(read, b"HEADxy\0\0");
        read.clear();
        sound().read_from(5).read_to_end(&mut read).unwrap();
        assert_eq!(read, b"y\0\0");
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_file_that_broke_off_is_an_error_and_not_the_end() {
        let path = scratch("broken");
        fs::write(&path, b"abc").unwrap();
        let growth = Growth::default();
        growth.finish(false);
        let mut read = Vec::new();
        let content = Content::growing(open(&path).unwrap(), growth, 9);
        assert!(content.read_from(0).read_to_end(&mut read).is_err());
        assert_eq!(read, b"abc");
        fs::remove_file(path).unwrap();
    }
}
