//! End-to-end tests against a real mpv, without picture or sound. They need
//! `mpv` and `ffmpeg` on the PATH and are therefore opt-in:
//! `cargo test -- --include-ignored`.

use std::path::PathBuf;
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

use audioroute_lib::error::AppError;
use audioroute_lib::player::{FOLLOWER, MASTER, MpvOptions, Player, PlayerState};

/// Sync quality we expect once playback has settled, in ms.
const TOLERANCE_MS: f64 = 30.0;

fn options() -> MpvOptions {
    MpvOptions {
        extra_args: vec!["--vo=null".to_string(), "--ao=null".to_string()],
        ..MpvOptions::default()
    }
}

/// A 30 s film with a picture, a German AAC track and an English AC3 track.
fn film(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("audioroute-{}-{name}.mkv", std::process::id()));
    let status = Command::new("ffmpeg")
        .args(["-loglevel", "error", "-y"])
        .args([
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=160x120:rate=25:duration=30",
        ])
        .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=30"])
        .args(["-f", "lavfi", "-i", "sine=frequency=880:duration=30"])
        .args(["-map", "0:v", "-map", "1:a", "-map", "2:a"])
        .args(["-c:v", "mpeg4", "-c:a:0", "aac", "-c:a:1", "ac3"])
        .args([
            "-metadata:s:a:0",
            "language=deu",
            "-metadata:s:a:0",
            "title=Deutsch",
        ])
        .args(["-metadata:s:a:1", "language=eng"])
        .arg(&path)
        .status()
        .expect("ffmpeg must be installed for this test");
    assert!(status.success(), "ffmpeg could not create the test film");
    path
}

/// Polls until `done` holds or `timeout` passes; returns the last state.
fn wait_for(
    player: &Player,
    timeout: Duration,
    done: impl Fn(&PlayerState) -> bool,
) -> PlayerState {
    let deadline = Instant::now() + timeout;
    loop {
        let state = player.state();
        if done(&state) || Instant::now() > deadline {
            return state;
        }
        sleep(Duration::from_millis(50));
    }
}

fn in_sync(state: &PlayerState) -> bool {
    // Every output after the first must be playing and close to its target.
    state.slots[FOLLOWER..].iter().all(|slot| {
        slot.drift_ms
            .is_some_and(|drift| drift.abs() < TOLERANCE_MS)
    })
}

fn drifts(state: &PlayerState) -> Vec<Option<f64>> {
    state.slots.iter().map(|slot| slot.drift_ms).collect()
}

#[test]
#[ignore = "needs mpv and ffmpeg"]
fn film_tracks_are_listed_and_split_across_outputs() {
    let film = film("tracks");
    let player = Player::new(options()).unwrap();
    player.load(MASTER, &film).unwrap();
    let state = player.load(FOLLOWER, &film).unwrap();

    let a = &state.slots[MASTER];
    let b = &state.slots[FOLLOWER];
    assert_eq!(a.tracks.len(), 2);
    assert_eq!(a.tracks[0].lang.as_deref(), Some("deu"));
    assert_eq!(a.tracks[0].title.as_deref(), Some("Deutsch"));
    assert_eq!(a.tracks[1].lang.as_deref(), Some("eng"));
    assert_eq!(a.tracks[1].codec.as_deref(), Some("ac3"));
    assert!(a.has_video);
    assert_eq!(a.track, Some(1));
    assert_eq!(
        b.track,
        Some(2),
        "output B should start on the other language"
    );
    assert!((state.duration - 30.0).abs() < 0.5);
    assert!(!state.playing);
    let _ = std::fs::remove_file(film);
}

#[test]
#[ignore = "needs mpv and ffmpeg"]
fn both_outputs_stay_together_through_play_seek_and_pause() {
    let film = film("sync");
    let player = Player::new(options()).unwrap();
    player.load(MASTER, &film).unwrap();
    player.load(FOLLOWER, &film).unwrap();

    player.play().unwrap();
    let state = wait_for(&player, Duration::from_secs(4), |s| {
        s.position > 1.0 && in_sync(s)
    });
    assert!(state.playing);
    assert!(state.position > 1.0, "playback did not advance: {state:?}");
    assert!(
        in_sync(&state),
        "not in sync after start: {:?}",
        drifts(&state)
    );

    player.seek(15.0).unwrap();
    let state = wait_for(&player, Duration::from_secs(5), |s| {
        s.position > 16.0 && in_sync(s)
    });
    assert!(
        state.position > 16.0 && state.position < 22.0,
        "seek did not land: {}",
        state.position
    );
    assert!(
        in_sync(&state),
        "not in sync after seek: {:?}",
        drifts(&state)
    );

    let state = player.pause().unwrap();
    assert!(!state.playing);
    let before = wait_for(&player, Duration::from_millis(400), |_| false).position;
    let after = wait_for(&player, Duration::from_millis(400), |_| false).position;
    assert!((after - before).abs() < 0.05, "position moved while paused");

    let state = player.stop().unwrap();
    assert_eq!(state.position, 0.0);
    let _ = std::fs::remove_file(film);
}

#[test]
#[ignore = "needs mpv and ffmpeg"]
fn offset_delays_output_b_and_can_change_while_playing() {
    let film = film("offset");
    let player = Player::new(options()).unwrap();
    player.load(MASTER, &film).unwrap();
    player.load(FOLLOWER, &film).unwrap();
    player.set_offset(FOLLOWER, 1500.0).unwrap();

    player.play().unwrap();
    // B has nothing to play until A has passed the offset.
    let early = wait_for(&player, Duration::from_secs(2), |s| s.position > 0.6);
    assert!(
        early.position < 1.4,
        "test too slow to observe the waiting phase"
    );
    assert_eq!(
        early.slots[FOLLOWER].drift_ms, None,
        "B must wait while A is inside the offset"
    );

    let state = wait_for(&player, Duration::from_secs(6), |s| {
        s.position > 2.5 && in_sync(s)
    });
    assert!(in_sync(&state), "B did not join in: {:?}", drifts(&state));

    // A small correction is taken up by speed, a large one by seeking.
    player.set_offset(FOLLOWER, 1420.0).unwrap();
    sleep(Duration::from_millis(300));
    let state = wait_for(&player, Duration::from_secs(5), in_sync);
    assert!(
        in_sync(&state),
        "small offset change not followed: {:?}",
        drifts(&state)
    );
    player.set_offset(FOLLOWER, -2000.0).unwrap();
    sleep(Duration::from_millis(300));
    let state = wait_for(&player, Duration::from_secs(5), in_sync);
    assert!(
        in_sync(&state),
        "large offset change not followed: {:?}",
        drifts(&state)
    );
    assert_eq!(state.slots[FOLLOWER].offset_ms, -2000.0);
    let _ = std::fs::remove_file(film);
}

#[test]
#[ignore = "needs mpv and ffmpeg"]
fn further_outputs_join_in_with_their_own_offset() {
    let film = film("more");
    let player = Player::new(options()).unwrap();
    player.load(MASTER, &film).unwrap();
    player.load(FOLLOWER, &film).unwrap();
    player.play().unwrap();
    wait_for(&player, Duration::from_secs(4), |s| {
        s.position > 1.0 && in_sync(s)
    });

    // Added while playing: gets the film, and with both tracks taken the first one.
    let state = player.add_slot().unwrap();
    assert_eq!(state.slots.len(), 3);
    assert_eq!(state.slots[2].file_name, state.slots[MASTER].file_name);
    assert_eq!(state.slots[2].track, Some(1));
    assert!(state.playing, "adding an output must not stop playback");
    player.set_offset(2, 300.0).unwrap();
    player.add_slot().unwrap();
    player.set_offset(3, -300.0).unwrap();

    let state = wait_for(&player, Duration::from_secs(8), |s| {
        s.slots.len() == 4 && in_sync(s)
    });
    assert!(in_sync(&state), "outputs not in sync: {:?}", drifts(&state));
    assert_eq!(state.slots[2].offset_ms, 300.0);
    assert_eq!(state.slots[3].offset_ms, -300.0);

    // Removing one in the middle leaves the rest playing in sync.
    let state = player.remove_slot(FOLLOWER).unwrap();
    assert_eq!(state.slots.len(), 3);
    assert_eq!(state.slots[1].offset_ms, 300.0);
    sleep(Duration::from_millis(300));
    let state = wait_for(&player, Duration::from_secs(5), in_sync);
    assert!(state.playing);
    assert!(
        in_sync(&state),
        "not in sync after removal: {:?}",
        drifts(&state)
    );

    assert!(matches!(
        player.set_offset(MASTER, 10.0),
        Err(AppError::MasterOffset)
    ));
    assert!(matches!(
        player.remove_slot(MASTER),
        Err(AppError::SlotRequired)
    ));
    let _ = std::fs::remove_file(film);
}

#[test]
#[ignore = "needs mpv and ffmpeg"]
fn settings_survive_and_bad_input_is_rejected() {
    let film = film("settings");
    let player = Player::new(options()).unwrap();
    // Settings made before a file is loaded apply once it is.
    player.set_volume(FOLLOWER, 40.0).unwrap();
    player.set_muted(MASTER, true).unwrap();
    player.load(MASTER, &film).unwrap();
    let state = player.load(FOLLOWER, &film).unwrap();
    assert_eq!(state.slots[FOLLOWER].volume, 40.0);
    assert!(state.slots[MASTER].muted);

    let state = player.set_track(FOLLOWER, 1).unwrap();
    assert_eq!(state.slots[FOLLOWER].track, Some(1));
    assert!(player.set_track(FOLLOWER, 9).is_err());
    assert!(matches!(
        player.set_volume(5, 10.0),
        Err(AppError::BadSlot(5))
    ));
    assert_eq!(
        player.set_volume(MASTER, 250.0).unwrap().slots[MASTER].volume,
        100.0
    );

    let state = player.clear(FOLLOWER).unwrap();
    assert!(state.slots[FOLLOWER].path.is_none());
    assert!(state.slots[FOLLOWER].tracks.is_empty());
    assert!(state.slots[MASTER].path.is_some());
    let _ = std::fs::remove_file(film);
}

#[test]
#[ignore = "needs mpv and ffmpeg"]
fn unreadable_and_silent_files_are_reported() {
    let player = Player::new(options()).unwrap();
    let missing = std::env::temp_dir().join("audioroute-gibt-es-nicht.mkv");
    assert!(matches!(
        player.load(MASTER, &missing),
        Err(AppError::Unreadable(_))
    ));
    assert!(matches!(player.play(), Err(AppError::NothingLoaded)));

    let silent = std::env::temp_dir().join(format!("audioroute-{}-silent.mkv", std::process::id()));
    let status = Command::new("ffmpeg")
        .args([
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=160x120:rate=25:duration=2",
        ])
        .args(["-c:v", "mpeg4"])
        .arg(&silent)
        .status()
        .expect("ffmpeg must be installed for this test");
    assert!(status.success());
    assert!(matches!(
        player.load(MASTER, &silent),
        Err(AppError::NoAudio(_))
    ));
    let _ = std::fs::remove_file(silent);
}

#[test]
#[ignore = "needs mpv and ffmpeg"]
fn devices_are_listed_and_can_be_tested() {
    let player = Player::new(options()).unwrap();
    let devices = player.devices().unwrap();
    assert!(devices.iter().any(|d| d.name == "auto" && d.preferred));
    player.test_device("auto").unwrap();
}

#[test]
fn missing_mpv_is_reported_as_such() {
    let player = Player::new(MpvOptions {
        binary: PathBuf::from("mpv-das-es-nicht-gibt"),
        extra_args: Vec::new(),
    })
    .unwrap();
    assert!(matches!(player.devices(), Err(AppError::MpvNotFound)));
}
