//! How fast the app may transfer data, set by the user. What browsers fetch
//! and send shares one budget; yt-dlp gets the limit as an argument.

use std::io::{self, Read};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// Bytes per second; 0 for no limit.
static LIMIT: AtomicU64 = AtomicU64::new(0);
/// Until when the budget is used up by what was passed on already.
static BUSY_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);

/// Pieces of a second in which data is passed on, so that it flows evenly.
const PIECES: u64 = 20;

/// Sets the limit in Mbit/s; 0 takes it away.
pub fn set_limit(megabits: u32) {
    LIMIT.store(u64::from(megabits) * 1_000_000 / 8, Ordering::Relaxed);
}

/// The limit in bytes per second, `None` without one.
pub fn limit() -> Option<u64> {
    Some(LIMIT.load(Ordering::Relaxed)).filter(|limit| *limit > 0)
}

/// Passes on what `R` reads, no faster than the limit allows all together.
pub struct Throttled<R>(pub R);

impl<R: Read> Read for Throttled<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let Some(limit) = limit() else {
            return self.0.read(buffer);
        };
        let most = usize::try_from(limit / PIECES)
            .unwrap_or(usize::MAX)
            .max(1024);
        let end = buffer.len().min(most);
        let count = self.0.read(&mut buffer[..end])?;
        let wait = {
            let mut busy = BUSY_UNTIL.lock().unwrap_or_else(PoisonError::into_inner);
            let now = Instant::now();
            let from = busy.map_or(now, |until| until.max(now));
            *busy = Some(from + Duration::from_secs_f64(count as f64 / limit as f64));
            from - now
        };
        thread::sleep(wait);
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_readers_together_keep_to_the_limit() {
        // 8 Mbit/s are a million bytes a second.
        set_limit(8);
        assert_eq!(limit(), Some(1_000_000));
        let started = Instant::now();
        let readers: Vec<_> = (0..2)
            .map(|_| {
                thread::spawn(|| {
                    let mut read = Vec::new();
                    Throttled(io::repeat(7).take(200_000))
                        .read_to_end(&mut read)
                        .unwrap();
                    read.len()
                })
            })
            .collect();
        for reader in readers {
            assert_eq!(reader.join().unwrap(), 200_000);
        }
        let took = started.elapsed();
        assert!(took > Duration::from_millis(300), "{took:?}");
        assert!(took < Duration::from_secs(3), "{took:?}");
        set_limit(0);
        assert_eq!(limit(), None);
    }
}
