//! What was set up last, kept without being asked and brought back at the
//! next start: outputs, sources, pool, volume, speed and position.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use crate::lang::Lang;
use crate::log;
use crate::player::Player;
use crate::setup::Setup;

const FILE_NAME: &str = "last.srproj";
/// How often it is looked whether there is something new to keep.
const LOOK: Duration = Duration::from_secs(5);

#[derive(Debug, PartialEq)]
enum Stage {
    /// The last state is still being loaded; what is there now is not worth keeping.
    Loading,
    /// Not everything came back, say because a drive or the network is
    /// missing. The file stays until the user changes something.
    Incomplete(Setup),
    /// The file holds this.
    Kept(Setup),
}

pub struct Last {
    file: PathBuf,
    stage: Mutex<Stage>,
}

impl Last {
    pub fn new(dir: &Path) -> Self {
        // Up to version 1.5 the file had another ending.
        let (old, new) = (dir.join("last.asproj"), dir.join(FILE_NAME));
        if old.is_file() && !new.exists() {
            let _ = std::fs::rename(old, new);
        }
        Self {
            file: dir.join(FILE_NAME),
            stage: Mutex::new(Stage::Loading),
        }
    }

    /// Brings the last state back and keeps it from then on, in the background.
    pub fn follow(self: &Arc<Self>, player: &Arc<Player>) {
        let (last, player) = (Arc::clone(self), Arc::clone(player));
        thread::spawn(move || {
            last.restore(&player);
            loop {
                thread::sleep(LOOK);
                last.keep(&player);
            }
        });
    }

    pub fn restore(&self, player: &Player) {
        let saved = if self.file.exists() {
            Setup::load(&self.file)
                .inspect_err(|error| log::warning("last", error.message(Lang::En)))
                .ok()
        } else {
            None
        };
        if let Some(saved) = &saved
            && let Err(error) = player.apply_setup(saved)
        {
            log::warning("last", error.message(Lang::En));
        }
        let now = player.last_setup();
        let whole = saved.is_none_or(|saved| settled(&saved) == settled(&now));
        *self.lock() = if whole {
            Stage::Kept(now)
        } else {
            Stage::Incomplete(settled(&now))
        };
    }

    /// Writes the state if it is another than the one kept.
    pub fn keep(&self, player: &Player) {
        let mut stage = self.lock();
        if *stage == Stage::Loading {
            return;
        }
        let now = player.last_setup();
        let same = match &*stage {
            Stage::Loading => true,
            Stage::Incomplete(after) => *after == settled(&now),
            Stage::Kept(kept) => *kept == now,
        };
        if same {
            return;
        }
        match now.clone().stamped().save(&self.file) {
            Ok(_) => *stage = Stage::Kept(now),
            Err(error) => log::warning("last", format!("could not be kept: {error}")),
        }
    }

    /// Keeps the state one last time, before the player ends: what it shows
    /// after that is not what the user left.
    pub fn finish(&self, player: &Player) {
        self.keep(player);
        *self.lock() = Stage::Loading;
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Stage> {
        self.stage.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The setup without what changes by itself, and with the pool in one order:
/// loading puts what the outputs play first.
fn settled(setup: &Setup) -> Setup {
    let gains = setup.pool_gains.iter().copied();
    let mut entries: Vec<_> = setup
        .pool
        .iter()
        .cloned()
        .zip(gains.chain(std::iter::repeat(0.0)))
        .collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    let (pool, pool_gains) = entries.into_iter().unzip();
    Setup {
        version: 0,
        saved_at: 0,
        position: None,
        pool,
        pool_gains,
        ..setup.clone()
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::player::MpvOptions;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "audio-sync-route-last-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn player() -> Player {
        Player::new(MpvOptions::default()).unwrap()
    }

    #[test]
    fn the_last_state_comes_back() {
        let dir = scratch("back");
        let first = player();
        let last = Last::new(&dir);
        // Nothing is written before the old state is there.
        last.keep(&first);
        assert!(!last.file.exists());
        last.restore(&first);
        first.add_slot(false).unwrap();
        first.set_name(1, "Anna").unwrap();
        first.set_offset(1, 250.0).unwrap();
        first.set_general_volume(40.0).unwrap();
        first.set_speed(1.5).unwrap();
        last.keep(&first);

        let second = player();
        Last::new(&dir).restore(&second);
        assert_eq!(second.last_setup(), first.last_setup());
        let state = second.state();
        assert_eq!((state.volume, state.speed), (40.0, 1.5));
        assert_eq!(state.slots[1].offset_ms, 250.0);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn what_is_missing_today_is_not_forgotten() {
        let dir = scratch("missing");
        let gone = r#"{"version":1,"outputs":[{"source":"/gibt/es/nicht.mkv"},{}]}"#;
        let last = Last::new(&dir);
        fs::write(&last.file, gone).unwrap();
        let player = player();
        last.restore(&player);
        last.keep(&player);
        assert_eq!(fs::read_to_string(&last.file).unwrap(), gone);
        // The user goes on with something else.
        player.set_name(0, "Neu").unwrap();
        last.keep(&player);
        assert!(
            !fs::read_to_string(&last.file)
                .unwrap()
                .contains("nicht.mkv")
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_order_of_the_pool_is_no_difference() {
        let saved = Setup {
            pool: vec!["b.mp3".to_string(), "a.mp3".to_string()],
            pool_gains: vec![2.0, 0.0],
            position: Some(12.0),
            ..player().last_setup()
        };
        let back = Setup {
            pool: vec!["a.mp3".to_string(), "b.mp3".to_string()],
            pool_gains: vec![0.0, 2.0],
            position: None,
            ..saved.clone()
        };
        assert_eq!(settled(&saved), settled(&back));
        let other = Setup {
            pool: vec!["a.mp3".to_string()],
            ..saved.clone()
        };
        assert_ne!(settled(&saved), settled(&other));
    }

    #[test]
    fn nothing_is_kept_once_the_app_ends() {
        let dir = scratch("finish");
        let player = player();
        let last = Last::new(&dir);
        last.restore(&player);
        player.set_name(0, "Kino").unwrap();
        last.finish(&player);
        let kept = fs::read_to_string(&last.file).unwrap();
        assert!(kept.contains("Kino"));
        // What the player shows while it ends is not what the user left.
        player.shutdown();
        player.set_name(0, "Ende").unwrap();
        last.keep(&player);
        assert_eq!(fs::read_to_string(&last.file).unwrap(), kept);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_damaged_file_is_no_obstacle() {
        let dir = scratch("damaged");
        let last = Last::new(&dir);
        fs::write(&last.file, "{ kaputt").unwrap();
        let player = player();
        last.restore(&player);
        player.set_name(0, "Neu").unwrap();
        last.keep(&player);
        assert!(Setup::load(&last.file).is_ok());
        fs::remove_dir_all(dir).unwrap();
    }
}
