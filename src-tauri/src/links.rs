//! Which browsers are linked to which output right now. A linked browser asks
//! for the clock all the time and names its output with it; one that has
//! fallen silent is forgotten.

use std::collections::HashMap;
use std::time::{Duration, Instant};

/// A browser asks twice a second; this forgives a few lost answers.
const FORGET_AFTER: Duration = Duration::from_secs(4);
/// The remote control has no login, so what it can fill up is limited.
const MAX_BROWSERS: usize = 64;
const MAX_ID_CHARS: usize = 40;

#[derive(Debug, Default)]
pub struct Links {
    browsers: HashMap<String, (usize, Instant)>,
}

impl Links {
    /// Notes that the browser `id` is linked to the output `slot`.
    pub fn seen(&mut self, id: &str, slot: usize, now: Instant) {
        if id.is_empty() || id.chars().count() > MAX_ID_CHARS {
            return;
        }
        self.browsers
            .retain(|_, (_, at)| now.duration_since(*at) < FORGET_AFTER);
        if self.browsers.len() < MAX_BROWSERS || self.browsers.contains_key(id) {
            self.browsers.insert(id.to_string(), (slot, now));
        }
    }

    /// How many browsers are linked to the output `slot`.
    pub fn count(&self, slot: usize, now: Instant) -> usize {
        self.browsers
            .values()
            .filter(|(linked, at)| *linked == slot && now.duration_since(*at) < FORGET_AFTER)
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_browser_counts_once_and_where_it_was_seen_last() {
        let (mut links, now) = (Links::default(), Instant::now());
        links.seen("a", 1, now);
        links.seen("a", 1, now);
        links.seen("b", 1, now);
        assert_eq!((links.count(0, now), links.count(1, now)), (0, 2));
        links.seen("a", 0, now);
        assert_eq!((links.count(0, now), links.count(1, now)), (1, 1));
    }

    #[test]
    fn a_silent_browser_is_forgotten() {
        let (mut links, now) = (Links::default(), Instant::now());
        links.seen("a", 1, now);
        assert_eq!(links.count(1, now + FORGET_AFTER), 0);
    }

    #[test]
    fn strangers_cannot_fill_it_up() {
        let (mut links, now) = (Links::default(), Instant::now());
        links.seen("", 0, now);
        links.seen(&"x".repeat(MAX_ID_CHARS + 1), 0, now);
        assert_eq!(links.count(0, now), 0);
        for id in 0..MAX_BROWSERS + 5 {
            links.seen(&id.to_string(), 0, now);
        }
        assert_eq!(links.count(0, now), MAX_BROWSERS);
    }
}
