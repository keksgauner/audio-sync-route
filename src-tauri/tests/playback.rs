//! End-to-end tests against a real mpv, without picture or sound. They need
//! `mpv` and `ffmpeg` on the PATH and are therefore opt-in:
//! `cargo test -- --include-ignored`.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use audio_sync_route_lib::error::AppError;
use audio_sync_route_lib::last::Last;
use audio_sync_route_lib::listen::ListenState;
use audio_sync_route_lib::player::{
    BrowserPicture, FOLLOWER, MASTER, MpvOptions, Player, PlayerState,
};
use audio_sync_route_lib::pool::PoolStatus;
use audio_sync_route_lib::waveform::WaveformState;

/// Sync quality we expect once playback has settled, in ms.
const TOLERANCE_MS: f64 = 30.0;
/// How long an output may take to line up on a stream. Seeks in a stream are
/// less exact than in a file, with older mpv (0.34) by up to a quarter of a
/// second, and a slow test machine adds its own delays.
const STREAM_PATIENCE: Duration = Duration::from_secs(15);

fn options() -> MpvOptions {
    MpvOptions {
        extra_args: vec!["--vo=null".to_string(), "--ao=null".to_string()],
        ..MpvOptions::default()
    }
}

/// A 30 s film with a picture, a German AAC track and an English AC3 track.
fn film(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "audio-sync-route-{}-{name}.mkv",
        std::process::id()
    ));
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

/// A player with the output the app starts with and one more.
fn two_outputs(options: MpvOptions) -> Player {
    let player = Player::new(options).unwrap();
    player.add_slot(false).unwrap();
    player
}

/// A folder for one test's stream files.
fn stream_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("audio-sync-route-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// ffmpeg arguments for an HLS stream with a picture and two languages,
/// the way film publishers offer them.
fn hls_args(command: &mut Command) -> &mut Command {
    command
        .args(["-map", "0:v", "-map", "1:a", "-map", "2:a"])
        .args(["-c:v", "libx264", "-preset", "ultrafast", "-g", "25"])
        .args(["-c:a", "aac", "-ac", "2", "-f", "hls", "-hls_time", "1"])
        .args([
            "-var_stream_map",
            "v:0,agroup:ton a:0,agroup:ton,language:deu,default:yes a:1,agroup:ton,language:eng",
        ])
        .args(["-master_pl_name", "master.m3u8"])
}

/// Endless test picture and two tones, delivered in real time.
fn live_inputs(command: &mut Command) -> &mut Command {
    command
        .args(["-loglevel", "error", "-y"])
        .args(["-re", "-f", "lavfi", "-i", "testsrc=size=160x120:rate=25"])
        .args(["-re", "-f", "lavfi", "-i", "sine=frequency=440"])
        .args(["-re", "-f", "lavfi", "-i", "sine=frequency=880"])
}

/// Serves a folder over HTTP on a free local port until the test ends.
fn serve(dir: &Path) -> String {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let port = server.server_addr().to_ip().unwrap().port();
    let dir = dir.to_path_buf();
    std::thread::spawn(move || {
        for request in server.incoming_requests() {
            let name = request.url().trim_start_matches('/').to_string();
            let _ = match std::fs::read(dir.join(&name)) {
                Ok(content) if !name.contains("..") => {
                    request.respond(tiny_http::Response::from_data(content))
                }
                _ => request.respond(tiny_http::Response::empty(404)),
            };
        }
    });
    format!("http://127.0.0.1:{port}")
}

/// Stops the live encoder when the test ends, also when it fails.
struct Encoder(Child);

impl Drop for Encoder {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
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
    // Every output but the main one must be playing and close to its target.
    state
        .slots
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != state.master)
        .all(|(_, slot)| {
            slot.drift_ms
                .is_some_and(|drift| drift.abs() < TOLERANCE_MS)
        })
}

/// Watches the outputs for a few seconds; goes into the message of a failed check.
fn trace(player: &Player) -> String {
    let mut lines = Vec::new();
    for _ in 0..8 {
        lines.push(format!("position {:.3}", player.state().position));
        lines.extend(player.diagnostics());
        sleep(Duration::from_millis(400));
    }
    format!("\n{}", lines.join("\n"))
}

fn drifts(state: &PlayerState) -> Vec<Option<f64>> {
    state.slots.iter().map(|slot| slot.drift_ms).collect()
}

#[test]
#[ignore = "needs mpv and ffmpeg"]
fn film_tracks_are_listed_and_split_across_outputs() {
    let film = film("tracks");
    let player = two_outputs(options());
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
    let player = two_outputs(options());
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
    let player = two_outputs(options());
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
    // A fifth of a second is still evened out by speed, and without dawdling:
    // outputs must not be heard apart for long.
    player.set_offset(FOLLOWER, 1220.0).unwrap();
    let changed = Instant::now();
    sleep(Duration::from_millis(300));
    let state = wait_for(&player, Duration::from_secs(5), in_sync);
    assert!(
        in_sync(&state),
        "medium offset change not followed: {:?}",
        drifts(&state)
    );
    assert!(
        changed.elapsed() < Duration::from_millis(2500),
        "200 ms took {:?} to even out",
        changed.elapsed()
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
    let player = two_outputs(options());
    player.load(MASTER, &film).unwrap();
    player.load(FOLLOWER, &film).unwrap();
    player.play().unwrap();
    wait_for(&player, Duration::from_secs(4), |s| {
        s.position > 1.0 && in_sync(s)
    });

    // Added while playing: gets the film, and with both tracks taken the first one.
    let state = player.add_slot(true).unwrap();
    assert_eq!(state.slots.len(), 3);
    assert_eq!(state.slots[2].file_name, state.slots[MASTER].file_name);
    assert_eq!(state.slots[2].track, Some(1));
    assert!(state.playing, "adding an output must not stop playback");
    player.set_offset(2, 300.0).unwrap();
    player.add_slot(true).unwrap();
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
fn another_output_becomes_the_main_one_while_playing() {
    let film = film("main");
    let player = two_outputs(options());
    player.load(MASTER, &film).unwrap();
    player.load(FOLLOWER, &film).unwrap();
    player.set_offset(FOLLOWER, 500.0).unwrap();
    player.play().unwrap();
    let before = wait_for(&player, Duration::from_secs(5), |s| {
        s.position > 1.5 && in_sync(s)
    });
    assert_eq!(before.master, MASTER);

    // What is heard stays lined up: the starts are counted from the new main output.
    let state = player.set_master(FOLLOWER).unwrap();
    assert_eq!(state.master, FOLLOWER);
    assert_eq!(state.slots[FOLLOWER].offset_ms, 0.0);
    assert_eq!(state.slots[MASTER].offset_ms, -500.0);
    assert!(
        state.playing,
        "changing the main output must not stop playback"
    );
    assert!(state.slots[FOLLOWER].has_video);
    let state = wait_for(&player, Duration::from_secs(6), |s| {
        s.playing && s.slots[MASTER].drift_ms.is_some() && in_sync(s)
    });
    assert!(
        in_sync(&state) && state.slots[MASTER].drift_ms.is_some(),
        "not in sync after the change: {:?}{}",
        drifts(&state),
        trace(&player)
    );
    // The new main output is half a second behind the old one.
    assert!(
        state.position > before.position - 0.7,
        "playback jumped back: {} -> {}",
        before.position,
        state.position
    );
    assert!(state.slots[FOLLOWER].drift_ms.is_none());
    assert!(matches!(
        player.set_offset(FOLLOWER, 10.0),
        Err(AppError::MasterOffset)
    ));

    // It keeps its role wherever it is moved, and cannot be removed.
    let state = player.move_slot(FOLLOWER, MASTER).unwrap();
    assert_eq!(state.master, MASTER);
    assert_eq!(state.slots[FOLLOWER].offset_ms, -500.0);
    player.add_slot(true).unwrap();
    let state = player.move_slot(2, 0).unwrap();
    assert_eq!(state.master, 1);
    assert!(matches!(player.remove_slot(1), Err(AppError::SlotRequired)));
    let state = player.remove_slot(0).unwrap();
    assert_eq!(state.master, 0);
    let state = wait_for(&player, Duration::from_secs(6), |s| s.playing && in_sync(s));
    assert!(state.playing && in_sync(&state), "{:?}", drifts(&state));
    let _ = std::fs::remove_file(film);
}

#[test]
#[ignore = "needs mpv and ffmpeg"]
fn a_loaded_file_gets_a_waveform_and_keeps_it_in_the_cache() {
    let film = film("wave");
    let cache = stream_dir("wave-cache");
    let player = two_outputs(options());
    player.set_cache_dir(cache.clone());
    assert_eq!(player.waveform(MASTER).unwrap(), WaveformState::None);
    player.load(MASTER, &film).unwrap();
    // Off until asked for: nothing is worked out.
    assert!(!player.state().show_waveform);
    assert_eq!(player.waveform(MASTER).unwrap(), WaveformState::None);
    assert!(player.set_show_waveform(true).unwrap().show_waveform);

    let wait = |player: &Player| {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let state = player.waveform(MASTER).unwrap();
            if state != WaveformState::Pending || Instant::now() > deadline {
                return state;
            }
            sleep(Duration::from_millis(50));
        }
    };
    let WaveformState::Ready { bucket_ms, peaks } = wait(&player) else {
        panic!("no waveform for the film");
    };
    assert_eq!(bucket_ms, 25);
    // 30 s in pieces of 25 ms are 1200 peaks, four base64 letters for three.
    let count = peaks.len() / 4 * 3;
    assert!((1150..=1250).contains(&count), "{count} peaks");
    // A steady tone: loud throughout, so not the letter for silence everywhere.
    assert!(peaks.bytes().filter(|letter| *letter != b'A').count() > peaks.len() / 2);
    assert!(matches!(player.waveform(9), Err(AppError::BadSlot(9))));

    // A second app finds it in the cache, without mpv.
    let files: Vec<_> = std::fs::read_dir(&cache).unwrap().flatten().collect();
    assert_eq!(files.len(), 1, "one cache file and no leftovers: {files:?}");
    let other = two_outputs(options());
    other.set_cache_dir(cache.clone());
    other.set_show_waveform(true).unwrap();
    other.load(MASTER, &film).unwrap();
    assert_eq!(
        wait(&other),
        WaveformState::Ready {
            bucket_ms,
            peaks: peaks.clone()
        }
    );
    let _ = std::fs::remove_file(film);
    let _ = std::fs::remove_dir_all(cache);
}

#[test]
#[ignore = "needs mpv and ffmpeg"]
fn a_browser_gets_the_sound_of_an_output_and_a_running_clock() {
    use std::io::Read;

    let film = film("listen");
    let dir = stream_dir("listen-files");
    let player = two_outputs(options());
    player.set_listen_dir(dir.clone());
    player.load(MASTER, &film).unwrap();
    // Not allowed yet: nothing is written.
    assert_eq!(player.listen(MASTER).unwrap(), ListenState::None);
    player.set_allow_listening(true).unwrap();

    let deadline = Instant::now() + Duration::from_secs(20);
    let name = loop {
        match player.listen(MASTER).unwrap() {
            ListenState::Ready { file } => break file,
            ListenState::Pending if Instant::now() < deadline => sleep(Duration::from_millis(50)),
            other => panic!("no sound for the film: {other:?}"),
        }
    };
    // 30 s of stereo at 48 kHz with 16 bit, and a header in front.
    let content = player.listen_file(&name).expect("the file is there");
    let length = content.total();
    let mut file = content.read_from(0);
    let expected = 30 * 48_000 * 2 * 2;
    assert!(
        (expected - 200_000..expected + 200_000).contains(&length),
        "{length} bytes"
    );
    let mut header = [0_u8; 12];
    file.read_exact(&mut header).unwrap();
    // To its end, wherever the writing is right now.
    let rest = std::io::copy(&mut file, &mut std::io::sink()).unwrap();
    assert_eq!(rest + 12, length);
    assert_eq!((&header[..4], &header[8..]), (&b"RIFF"[..], &b"WAVE"[..]));
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut files: Vec<_> = Vec::new();
    while files.len() != 1 && Instant::now() < deadline {
        sleep(Duration::from_millis(50));
        files = std::fs::read_dir(&dir).unwrap().flatten().collect();
    }
    assert_eq!(files.len(), 1, "one file and no leftovers: {files:?}");
    // Forbidden again, the file is no longer handed out.
    player.set_allow_listening(false).unwrap();
    assert!(player.listen_file(&name).is_none());

    // The clock runs on between two sync steps instead of standing still.
    player.play().unwrap();
    wait_for(&player, Duration::from_secs(8), |state| {
        state.playing && state.position > 0.5
    });
    let first = player.clock();
    sleep(Duration::from_millis(20));
    let second = player.clock();
    assert!(first.playing && second.playing);
    let step = second.position - first.position;
    assert!(
        (0.005..0.3).contains(&step),
        "the clock moved {step} s in 20 ms"
    );
    let state = player.state();
    assert!((player.clock().position - state.position).abs() < 1.1);
    player.pause().unwrap();
    wait_for(&player, Duration::from_secs(8), |state| !state.playing);
    let (first, second) = (player.clock(), player.clock());
    assert!(!first.playing);
    assert_eq!(first.position, second.position);
    let _ = std::fs::remove_file(film);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "needs mpv and ffmpeg"]
fn settings_survive_and_bad_input_is_rejected() {
    let film = film("settings");
    let player = two_outputs(options());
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
    let player = two_outputs(options());
    let missing = std::env::temp_dir().join("audio-sync-route-gibt-es-nicht.mkv");
    assert!(matches!(
        player.load(MASTER, &missing),
        Err(AppError::Unreadable(_))
    ));
    assert!(matches!(player.play(), Err(AppError::NothingLoaded)));

    let silent = std::env::temp_dir().join(format!(
        "audio-sync-route-{}-silent.mkv",
        std::process::id()
    ));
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
    let player = two_outputs(options());
    let devices = player.devices().unwrap();
    assert!(devices.iter().any(|d| d.name == "auto" && d.preferred));
    player.test_device("auto", 0).unwrap();
    player.test_device("auto", 7).unwrap();
    assert!(matches!(
        player.test_device("none", 0),
        Err(AppError::DeviceUnavailable(_))
    ));
}

#[test]
#[ignore = "needs mpv and ffmpeg"]
fn an_output_without_a_device_keeps_step_silently() {
    let path = film("no-device");
    // No `--ao=null` here: the device alone must keep every output silent.
    let player = two_outputs(MpvOptions {
        extra_args: vec!["--vo=null".to_string()],
        ..MpvOptions::default()
    });
    player.set_device(MASTER, "none").unwrap();
    player.load(MASTER, &path).unwrap();
    player.load(FOLLOWER, &path).unwrap();
    assert_eq!(player.state().slots[FOLLOWER].device, "none");
    player.play().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let in_step = |state: &PlayerState| {
        state.position > 1.0
            && state.slots[FOLLOWER]
                .drift_ms
                .is_some_and(|drift| drift.abs() < TOLERANCE_MS)
    };
    while !in_step(&player.state()) && Instant::now() < deadline {
        sleep(Duration::from_millis(50));
    }
    assert!(in_step(&player.state()), "{:?}", player.diagnostics());
    // Switched while it plays, the output goes on.
    let state = player.set_remote_only(MASTER, true).unwrap();
    assert!(state.slots[MASTER].remote_only);
    assert!(player.set_remote_only(MASTER, false).unwrap().playing);
    let _ = std::fs::remove_file(path);
}

#[test]
#[ignore = "needs mpv and ffmpeg"]
fn a_further_picture_window_follows_the_film() {
    let film = film("pictures");
    let player = two_outputs(options());
    assert!(player.add_picture().is_err(), "nothing is loaded yet");
    player.load(0, &film).unwrap();
    let state = player.add_picture().unwrap();
    assert_eq!(state.pictures.len(), 1);
    assert_eq!(state.pictures[0].id, 2);
    player.play().unwrap();
    let close = |state: &PlayerState| {
        state
            .pictures
            .iter()
            .all(|picture| picture.drift_ms.is_some_and(|drift| drift.abs() < 120.0))
    };
    let state = wait_for(&player, Duration::from_secs(8), |state| {
        state.position > 2.0 && close(state)
    });
    assert!(close(&state), "picture drifts: {:?}", state.pictures);

    player.seek(20.0).unwrap();
    let state = wait_for(&player, Duration::from_secs(8), |state| {
        state.position > 21.0 && close(state)
    });
    assert!(close(&state), "after a seek: {:?}", state.pictures);

    assert_eq!(player.add_picture().unwrap().pictures.len(), 2);
    let state = player.remove_picture(2).unwrap();
    assert_eq!(state.pictures.len(), 1);
    assert_eq!(state.pictures[0].id, 3);
    assert!(player.remove_picture(2).is_err());
    // Another film, another main output: the window stays and follows.
    let id = |state: &PlayerState| state.pictures.iter().map(|p| p.id).collect::<Vec<_>>();
    assert_eq!(id(&player.load(0, &film).unwrap()), [3]);
    player.load(1, &film).unwrap();
    player.play().unwrap();
    let follows = |state: &PlayerState| state.position > 1.5 && close(state);
    let state = wait_for(&player, Duration::from_secs(8), follows);
    assert!(follows(&state), "after a load: {:?}", state.pictures);
    assert_eq!(id(&player.set_master(1).unwrap()), [3]);
    let state = wait_for(&player, Duration::from_secs(8), |state| {
        state.playing && close(state)
    });
    assert!(close(&state), "another main output: {:?}", state.pictures);
    // Without a source it waits, black, for the next film.
    assert_eq!(id(&player.clear(1).unwrap()), [3]);
    sleep(Duration::from_secs(1));
    assert_eq!(id(&player.state()), [3]);
    assert_eq!(id(&player.load(1, &film).unwrap()), [3]);
    player.play().unwrap();
    let state = wait_for(&player, Duration::from_secs(8), follows);
    assert!(follows(&state), "after a clear: {:?}", state.pictures);
    let _ = std::fs::remove_file(film);
}

#[test]
#[ignore = "needs mpv and ffmpeg"]
fn a_stream_plays_like_a_film() {
    let dir = stream_dir("vod");
    let mut ffmpeg = Command::new("ffmpeg");
    // Without `-re` the minute is written at once.
    ffmpeg
        .args(["-loglevel", "error", "-y", "-f", "lavfi"])
        .args(["-i", "testsrc=size=160x120:rate=25:duration=60"])
        .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=60"])
        .args(["-f", "lavfi", "-i", "sine=frequency=880:duration=60"]);
    let status = hls_args(&mut ffmpeg)
        .args(["-hls_playlist_type", "vod"])
        .arg(dir.join("spur_%v.m3u8"))
        .status()
        .expect("ffmpeg must be installed for this test");
    assert!(status.success(), "ffmpeg could not create the test stream");
    let url = format!("{}/master.m3u8", serve(&dir));

    let player = two_outputs(options());
    player.open(MASTER, &url).unwrap();
    let state = player.open(FOLLOWER, &url).unwrap();
    let a = &state.slots[MASTER];
    let b = &state.slots[FOLLOWER];
    assert!(a.is_stream && b.is_stream);
    assert_eq!(a.path.as_deref(), Some(url.as_str()));
    assert_eq!(a.file_name.as_deref(), Some("127.0.0.1 · master.m3u8"));
    let languages: Vec<_> = a.tracks.iter().map(|t| t.lang.as_deref()).collect();
    assert_eq!(languages, [Some("deu"), Some("eng")]);
    assert_ne!(
        a.track, b.track,
        "the languages should spread across the outputs"
    );
    assert!(a.has_video);
    assert!((state.duration - 60.0).abs() < 0.5, "{}", state.duration);
    // The sound may begin a few ms after the stream's start.
    assert!(state.position.abs() < 0.1, "{}", state.position);

    player.set_offset(FOLLOWER, 150.0).unwrap();
    player.play().unwrap();
    let state = wait_for(&player, STREAM_PATIENCE, in_sync);
    assert!(
        in_sync(&state),
        "after play: {:?}{}",
        drifts(&state),
        trace(&player)
    );

    player.seek(30.0).unwrap();
    sleep(Duration::from_millis(900));
    let state = wait_for(&player, STREAM_PATIENCE, in_sync);
    assert!(
        in_sync(&state),
        "after seek: {:?}{}",
        drifts(&state),
        trace(&player)
    );
    assert!(state.position > 30.0, "{}", state.position);
    assert!(!state.live, "a stream with a fixed length is not live");

    drop(player);
    let _ = std::fs::remove_dir_all(dir);
}

/// Asks for the sound of the main output until it is there; its length in bytes.
fn sound_length(player: &Player) -> u64 {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        match player.listen(MASTER).unwrap() {
            ListenState::Ready { file } => {
                let file = player.listen_file(&file).expect("the file is there");
                return file.total();
            }
            // Not yet: fetching, or mpv has not told the length of the stream so far.
            _ if Instant::now() < deadline => sleep(Duration::from_millis(50)),
            other => {
                let slot = &player.state().slots[MASTER];
                panic!(
                    "no sound for the stream: {other:?}, live {}, length {:?}, address {:?}",
                    slot.live, slot.duration, slot.address
                )
            }
        }
    }
}

#[test]
#[ignore = "needs mpv and ffmpeg"]
fn the_next_title_follows_on_the_outputs_that_played_the_last() {
    let dir = stream_dir("queue");
    let mut titles = Vec::new();
    for (name, seconds) in [("one.wav", "2"), ("two.wav", "3"), ("other.wav", "20")] {
        let path = dir.join(name);
        let status = Command::new("ffmpeg")
            .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!("sine=frequency=440:duration={seconds}"))
            .arg(&path)
            .status()
            .expect("ffmpeg must be installed for this test");
        assert!(status.success());
        titles.push(path.to_string_lossy().to_string());
    }
    let player = two_outputs(options());
    player.add_slot(false).unwrap();
    player.add_to_pool(&titles[..2]).unwrap();
    let state = wait_for(&player, Duration::from_secs(20), |state| {
        state.pool.iter().all(|item| item.duration.is_some())
    });
    let id = |name: &str| state.pool.iter().find(|item| item.path == name).unwrap().id;
    let (one, two) = (id(&titles[0]), id(&titles[1]));
    // Unknown entries are refused and leave the queue as it was.
    assert!(player.set_queue(vec![two, 999]).is_err());
    assert_eq!(player.set_queue(vec![two]).unwrap().queue, vec![two]);

    player.assign(MASTER, one, None).unwrap();
    player.assign(1, one, None).unwrap();
    player.load(2, Path::new(&titles[2])).unwrap();
    player.play().unwrap();
    let state = wait_for(&player, Duration::from_secs(15), |state| {
        state.slots[MASTER].path.as_deref() == Some(titles[1].as_str()) && state.playing
    });
    assert!(state.playing, "{}", trace(&player));
    assert_eq!(state.queue, Vec::<u32>::new());
    assert_eq!(state.slots[1].path.as_deref(), Some(titles[1].as_str()));
    // An output with something else keeps it.
    assert_eq!(state.slots[2].path.as_deref(), Some(titles[2].as_str()));
    // Without waiting for the end: on to the next one at once.
    player.set_queue(vec![one]).unwrap();
    player.next().unwrap();
    let state = wait_for(&player, Duration::from_secs(2), |state| {
        state.slots[MASTER].path.as_deref() == Some(titles[0].as_str()) && state.playing
    });
    assert!(
        state.playing && state.queue.is_empty(),
        "{}",
        trace(&player)
    );
    assert_eq!(
        state.slots[MASTER].path.as_deref(),
        Some(titles[0].as_str())
    );
    player.set_queue(vec![two]).unwrap();
    player.next().unwrap();
    wait_for(&player, Duration::from_secs(2), |state| {
        state.slots[MASTER].path.as_deref() == Some(titles[1].as_str()) && state.playing
    });
    // At the end of the last title playback just ends.
    let state = wait_for(&player, Duration::from_secs(10), |state| !state.playing);
    assert!(!state.playing);
    assert_eq!(
        state.slots[MASTER].path.as_deref(),
        Some(titles[1].as_str())
    );
    drop(player);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "needs mpv and ffmpeg"]
fn a_cut_entry_plays_from_its_start_to_its_end() {
    let dir = stream_dir("clip");
    let path = dir.join("long.wav");
    let status = Command::new("ffmpeg")
        .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i"])
        .args(["sine=frequency=440:duration=30"])
        .arg(&path)
        .status()
        .expect("ffmpeg must be installed for this test");
    assert!(status.success());
    let player = two_outputs(options());
    let state = player.load(MASTER, &path).unwrap();
    let id = state.pool[0].id;
    assert!(matches!(
        player.set_clip(id, Some(5.0), Some(4.0)),
        Err(AppError::BadClip)
    ));
    let state = player.set_clip(id, Some(10.0), Some(12.0)).unwrap();
    assert_eq!(
        (state.pool[0].clip_start, state.pool[0].clip_end),
        (Some(10.0), Some(12.0))
    );
    // Louder in the pool: it is so at once, and still after it was opened anew.
    let state = player.set_gain(id, 6.0).unwrap();
    assert_eq!((state.pool[0].gain, state.slots[MASTER].gain), (6.0, 6.0));
    let setup = player.setup();
    assert_eq!(setup.pool_gains, [6.0]);
    let state = player.load(MASTER, &path).unwrap();
    assert_eq!(state.slots[MASTER].gain, 6.0);
    assert_eq!(player.apply_setup(&setup).unwrap().slots[MASTER].gain, 6.0);
    let id = player.state().pool[0].id;
    let state = player.set_clip(id, Some(10.0), Some(12.0)).unwrap();
    assert_eq!(state.pool[0].gain, 6.0);
    let state = player.play().unwrap();
    assert!(state.position >= 9.9, "{}", state.position);
    let state = wait_for(&player, Duration::from_secs(10), |state| !state.playing);
    assert!(!state.playing);
    assert!((11.9..13.0).contains(&state.position), "{}", state.position);
    // Moved past the end by hand while paused, it is not over: the queue waits.
    player.pause().unwrap();
    player.seek(2.0).unwrap();
    player.play().unwrap();
    player.pause().unwrap();
    player.set_queue(vec![id]).unwrap();
    player.seek(20.0).unwrap();
    sleep(Duration::from_secs(1));
    assert_eq!(player.state().queue, vec![id]);
    player.set_queue(Vec::new()).unwrap();
    // Through, it begins anew at its start.
    let state = player.play().unwrap();
    // The sound clock runs a little behind the place mpv went to.
    assert!((9.7..11.0).contains(&state.position), "{}", state.position);
    drop(player);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "needs mpv and ffmpeg"]
fn a_playlist_plays_its_first_entry_and_browsers_hear_the_same() {
    let dir = stream_dir("playlist");
    for (name, seconds) in [("first.wav", "4"), ("second.wav", "9")] {
        let status = Command::new("ffmpeg")
            .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!("sine=frequency=440:duration={seconds}"))
            .arg(dir.join(name))
            .status()
            .expect("ffmpeg must be installed for this test");
        assert!(status.success());
    }
    let address = serve(&dir);
    std::fs::write(
        dir.join("list.m3u"),
        format!("#EXTM3U\n{address}/first.wav\n{address}/second.wav\n"),
    )
    .unwrap();
    let url = format!("{address}/list.m3u");

    let player = two_outputs(options());
    let sounds = stream_dir("playlist-sounds");
    player.set_listen_dir(sounds.clone());
    player.set_allow_listening(true).unwrap();
    let state = player.open(MASTER, &url).unwrap();
    // The address stays as entered; what plays is the first entry.
    assert_eq!(state.slots[MASTER].path.as_deref(), Some(url.as_str()));
    // Over the network mpv knows the whole length a moment after the start.
    let state = wait_for(&player, Duration::from_secs(5), |state| {
        (state.duration - 4.0).abs() < 0.2
    });
    assert!((state.duration - 4.0).abs() < 0.2, "{}", state.duration);

    // Only the first entry's 4 s of stereo at 48 kHz with 16 bit.
    let (length, expected) = (sound_length(&player), 4 * 48_000 * 2 * 2);
    assert!(
        (expected - 50_000..expected + 50_000).contains(&length),
        "{length} bytes"
    );

    // At its end mpv must not go on to the second entry.
    player.play().unwrap();
    sleep(Duration::from_secs(6));
    let state = player.state();
    assert!((state.duration - 4.0).abs() < 0.2, "{}", state.duration);
    drop(player);
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(sounds);
}

/// Needs the internet: a playlist of a video site, up to what a browser gets.
/// Run by hand: `cargo test --test playback video_site -- --ignored`, with
/// the playlist's address in `PLAYLIST_URL`.
#[test]
#[ignore = "needs mpv, yt-dlp and the internet"]
fn a_playlist_of_a_video_site_reaches_the_browser() {
    let Ok(url) = std::env::var("PLAYLIST_URL") else {
        eprintln!("skipped: PLAYLIST_URL is not set");
        return;
    };
    let (sounds, pictures) = (stream_dir("site-sounds"), stream_dir("site-pictures"));
    let player = two_outputs(options());
    player.set_listen_dir(sounds.clone());
    player.set_picture_dir(pictures.clone());
    let videos = stream_dir("site-videos");
    player.set_download_dir(videos.clone());
    player.set_allow_listening(true).unwrap();
    player.set_allow_picture(true).unwrap();
    let started = Instant::now();
    let state = player.open(MASTER, &url).unwrap();
    eprintln!("first output after {:?}", started.elapsed());
    let started = Instant::now();
    let state = player.open(FOLLOWER, &url).unwrap_or(state);
    eprintln!("second output after {:?}", started.elapsed());
    let started = Instant::now();
    let _ = sound_length(&player);
    eprintln!("a browser can listen after {:?}", started.elapsed());
    player.play().unwrap();
    let playing = wait_for(&player, STREAM_PATIENCE, |s| s.position > 2.0 && in_sync(s));
    assert!(
        in_sync(&playing),
        "{:?}{}",
        drifts(&playing),
        trace(&player)
    );
    eprintln!("still fetching: {:?}", playing.download);
    assert!(state.duration > 0.0 && state.slots[MASTER].has_video);

    let deadline = Instant::now() + Duration::from_secs(240);
    while player.browser_picture() == BrowserPicture::Pending {
        assert!(Instant::now() < deadline, "the picture takes too long");
        // Asked for at the same time, as a browser does.
        let _ = player.listen(MASTER);
        sleep(Duration::from_millis(500));
    }
    let (picture, kind) = player.picture_file().expect("the picture is there");
    eprintln!("{kind}, {} bytes", picture.total());
    let expected = state.duration * 48_000.0 * 4.0;
    let length = sound_length(&player) as f64;
    assert!((length / expected - 1.0).abs() < 0.02, "{length} bytes");
    drop(player);
    let _ = std::fs::remove_dir_all(sounds);
    let _ = std::fs::remove_dir_all(pictures);
    let _ = std::fs::remove_dir_all(videos);
}

/// Stands in for yt-dlp: tells of a picture and two languages, and hands them
/// out slowly, the way a site does. Every call is noted in `calls`.
#[cfg(unix)]
fn fake_site(dir: &Path) -> (PathBuf, String) {
    use std::os::unix::fs::PermissionsExt;
    // With the index in front, as the sites have it: the end is not needed to begin.
    const FLAGS: &str = "+dash+empty_moov+global_sidx+skip_trailer";
    let status = Command::new("ffmpeg")
        .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=size=640x360:rate=25:duration=60")
        .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=60"])
        .args(["-f", "lavfi", "-i", "sine=frequency=880:duration=60"])
        .args(["-map", "0:v", "-c:v", "libx264", "-preset", "ultrafast"])
        .args(["-g", "25", "-b:v", "1500k", "-movflags", FLAGS])
        .arg(dir.join("v.mp4"))
        .args(["-map", "0:v", "-c:v", "libx264", "-preset", "ultrafast"])
        .args(["-g", "25", "-b:v", "300k", "-movflags", FLAGS])
        .arg(dir.join("big.mp4"))
        .args(["-map", "1:a", "-c:a", "aac", "-b:a", "96k"])
        .args(["-movflags", FLAGS])
        .arg(dir.join("en.m4a"))
        .args(["-map", "2:a", "-c:a", "aac", "-b:a", "96k"])
        .args(["-movflags", FLAGS])
        .arg(dir.join("de.m4a"))
        .status()
        .expect("ffmpeg must be installed for this test");
    assert!(status.success());
    let size = |name: &str| std::fs::metadata(dir.join(name)).unwrap().len();
    let sound = |lang: &str| {
        let size = size(&format!("{lang}.m4a"));
        format!(
            r#"{{"format_id":"{lang}","ext":"m4a","vcodec":"none","acodec":"mp4a","language":"{lang}","protocol":"https","filesize":{size}}}"#
        )
    };
    let info = format!(
        r#"{{"live_status":"not_live","formats":[{},{},{{"format_id":"v","ext":"mp4","vcodec":"avc1","acodec":"none","height":360,"protocol":"https","filesize":{}}},
        {{"format_id":"big","ext":"mp4","vcodec":"vp9","acodec":"none","height":1440,"protocol":"https","filesize":{}}}]}}"#,
        sound("de"),
        sound("en"),
        size("v.mp4"),
        size("big.mp4")
    );
    std::fs::write(dir.join("info.json"), info).unwrap();
    let program = dir.join("yt-dlp");
    // The picture takes some six seconds to arrive.
    let script = r#"#!/bin/sh
if [ "$1" = --version ]; then echo 2026.12.12; exit; fi
here=$(dirname "$0")
while [ $# -gt 0 ]; do
  case "$1" in
  --dump-single-json) echo lookup >> "$here/calls"; cat "$here/info.json"; exit;;
  --format) format=$2;; --output) out=$2;; esac
  shift
done
echo "$format" >> "$here/calls"
set -- "$here/$format".m*
size=$(stat -c %s "$1")
step=1000000; [ "$size" -gt 6000000 ] && step=$((size / 12))
at=0
: > "$out.part"
while [ $((at * step)) -lt "$size" ]; do
  dd if="$1" bs="$step" skip="$at" count=1 >> "$out.part" 2>/dev/null
  at=$((at + 1)); sleep 0.5
  # A test that needs the picture to be on its way still keeps back its end.
  while [ "$format" = v ] && [ -e "$here/hold" ] && [ $((at * step)) -ge $((size - step)) ]; do sleep 0.1; done
done
mv "$out.part" "$out"
"#;
    std::fs::write(&program, script).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let port = server.server_addr().to_ip().unwrap().port();
    std::thread::spawn(move || {
        for request in server.incoming_requests() {
            let kind = tiny_http::Header::from_bytes("Content-Type", "text/html").unwrap();
            let page = tiny_http::Response::from_string("<html>").with_header(kind);
            let _ = request.respond(page);
        }
    });
    (program, format!("http://127.0.0.1:{port}/watch?v=1"))
}

#[cfg(unix)]
#[test]
#[ignore = "needs mpv and ffmpeg"]
fn a_video_of_a_site_is_fetched_once_and_plays_meanwhile() {
    let dir = stream_dir("site");
    let (ytdl, url) = fake_site(&dir);
    let hold = dir.join("hold");
    std::fs::write(&hold, "").unwrap();
    let (videos, sounds) = (dir.join("videos"), dir.join("sounds"));
    let options = || MpvOptions {
        ytdl: Some(ytdl.clone()),
        ..options()
    };
    let calls = || std::fs::read_to_string(dir.join("calls")).unwrap();
    let player = two_outputs(options());
    player.set_download_dir(videos.clone());
    player.set_listen_dir(sounds.clone());
    player.set_allow_listening(true).unwrap();
    player.set_allow_picture(true).unwrap();
    // Through the pool, which asks the site no more often than an output.
    player.add_to_pool(std::slice::from_ref(&url)).unwrap();
    let state = wait_for(&player, STREAM_PATIENCE, |s| {
        s.pool[0].status != PoolStatus::Loading
    });
    assert_eq!(state.pool[0].tracks.len(), 2, "{:?}", state.pool[0]);
    player.assign(MASTER, state.pool[0].id, None).unwrap();
    let state = player.open(FOLLOWER, &url).unwrap();
    assert_eq!(state.pool.len(), 1);
    assert!(state.download.is_some(), "it should still be on its way");
    let (a, b) = (&state.slots[MASTER], &state.slots[FOLLOWER]);
    assert!(a.is_stream && a.fetched && a.has_video && b.has_video);
    let languages: Vec<_> = a.tracks.iter().map(|t| t.lang.as_deref()).collect();
    assert_eq!(languages, [Some("en"), Some("de")]);
    assert_eq!(b.tracks.len(), 2);
    assert_eq!((a.track, b.track), (Some(1), Some(2)));
    assert!((state.duration - 60.0).abs() < 0.5, "{}", state.duration);

    // Playback and browsers do not wait for the end of it.
    player.play().unwrap();
    for slot in [MASTER, FOLLOWER] {
        let deadline = Instant::now() + Duration::from_secs(5);
        while player.listen(slot).unwrap() == ListenState::Pending {
            assert!(Instant::now() < deadline, "the sound takes too long");
            sleep(Duration::from_millis(50));
        }
        assert!(matches!(player.listen(slot), Ok(ListenState::Ready { .. })));
    }
    assert_eq!(player.browser_picture(), BrowserPicture::Ready);
    let (picture, kind) = player.picture_file().unwrap();
    assert_eq!(kind, "video/mp4");
    assert!(player.state().download.is_some());
    std::fs::remove_file(&hold).unwrap();
    let state = wait_for(&player, STREAM_PATIENCE, |s| s.position > 1.0 && in_sync(s));
    assert!(in_sync(&state), "{:?}{}", drifts(&state), trace(&player));
    // A place that has not arrived yet is waited for.
    player.seek(55.0).unwrap();
    let state = wait_for(&player, STREAM_PATIENCE, |s| {
        s.position > 56.0 && in_sync(s)
    });
    assert!(
        state.position > 56.0 && in_sync(&state),
        "{:?}{}",
        state.position,
        trace(&player)
    );
    let whole = std::io::copy(&mut picture.read_from(0), &mut std::io::sink()).unwrap();
    assert_eq!(whole, std::fs::metadata(dir.join("v.mp4")).unwrap().len());

    // What starts the players anew does not ask the site anew.
    let state = player.set_master(FOLLOWER).unwrap();
    assert!(
        state
            .slots
            .iter()
            .all(|slot| slot.fetched && slot.has_video)
    );
    player.add_picture().unwrap();
    player.reset().unwrap();
    player.open(MASTER, &url).unwrap();
    let mut asked: Vec<String> = calls().lines().map(str::to_string).collect();
    asked.sort();
    assert_eq!(asked, ["de", "en", "lookup", "v"]);
    drop(player);

    // Neither does the next session.
    let player = two_outputs(options());
    player.set_download_dir(videos);
    let state = player.open(MASTER, &url).unwrap();
    assert!(state.slots[MASTER].fetched && state.download.is_none());
    assert_eq!(calls().lines().count(), 4);
    drop(player);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "needs mpv and ffmpeg"]
fn outputs_play_tracks_from_the_pool() {
    let film = film("pool");
    let text = film.display().to_string();
    let player = two_outputs(options());
    let missing = "/gibt/es/nicht.mp3".to_string();
    player.add_to_pool(&[text.clone(), missing, text]).unwrap();
    let state = wait_for(&player, Duration::from_secs(10), |s| {
        s.pool.iter().all(|item| item.status != PoolStatus::Loading)
    });
    assert_eq!(state.pool.len(), 2);
    let item = &state.pool[0];
    assert_eq!((item.status, item.tracks.len()), (PoolStatus::Ready, 2));
    assert!(item.has_video && item.duration.is_some_and(|d| (d - 30.0).abs() < 0.5));
    let picture = item.picture.as_ref().unwrap();
    assert!(picture.width > Some(0) && picture.height > Some(0) && picture.fps > Some(0.0));
    assert!(item.tracks.iter().all(|track| track.sample_rate > Some(0)));
    assert_eq!(
        item.file_size,
        std::fs::metadata(&film).ok().map(|m| m.len())
    );
    assert_eq!(state.pool[1].status, PoolStatus::Failed);
    assert!(state.slots.iter().all(|slot| slot.path.is_none()));

    // The main output with the second track, the other gets the one left over.
    let id = item.id;
    player.assign(MASTER, id, Some(2)).unwrap();
    player.play().unwrap();
    let state = player.assign(FOLLOWER, id, None).unwrap();
    assert_eq!(state.slots[MASTER].track, Some(2));
    assert_eq!(state.slots[FOLLOWER].track, Some(1));
    assert!(state.playing, "the film goes on");
    let state = wait_for(&player, STREAM_PATIENCE, |s| s.position > 1.0 && in_sync(s));
    assert!(in_sync(&state), "{:?}", drifts(&state));
    // The same once more only changes the track.
    let state = player.assign(FOLLOWER, id, Some(2)).unwrap();
    assert_eq!(state.slots[FOLLOWER].track, Some(2));
    assert_eq!(state.pool.len(), 2);
    assert!(matches!(
        player.assign(FOLLOWER, id, Some(7)),
        Err(AppError::BadTrack(7))
    ));

    // The pool is part of a saved setup.
    let setup = player.setup();
    assert!(player.reset().unwrap().pool.is_empty());
    let state = player.apply_setup(&setup).unwrap();
    assert_eq!(state.pool.len(), 2);
    // Taken out of the pool, an entry also leaves the outputs that play it.
    let played = state.slots[FOLLOWER].path.clone().expect("it plays again");
    let id = state
        .pool
        .iter()
        .find(|item| item.path == played)
        .unwrap()
        .id;
    let state = player.remove_from_pool(id).unwrap();
    assert_eq!(state.pool.len(), 1);
    assert!(
        state
            .slots
            .iter()
            .all(|slot| slot.path.as_ref() != Some(&played))
    );
    drop(player);
    let _ = std::fs::remove_file(film);
}

#[cfg(unix)]
#[test]
#[ignore = "needs mpv and ffmpeg"]
fn a_video_of_a_site_goes_on_in_another_quality() {
    let dir = stream_dir("quality");
    let (ytdl, url) = fake_site(&dir);
    let calls = || std::fs::read_to_string(dir.join("calls")).unwrap();
    let player = two_outputs(MpvOptions {
        ytdl: Some(ytdl),
        ..options()
    });
    player.set_download_dir(dir.join("videos"));
    player.open(MASTER, &url).unwrap();
    let state = player.open(FOLLOWER, &url).unwrap();
    assert_eq!(state.slots[MASTER].height, Some(360));
    assert_eq!(state.slots[MASTER].heights, [360, 1440]);
    // No other picture comes of it, so nobody asks the site.
    player.set_max_height(Some(720)).unwrap();
    assert_eq!(calls().matches("lookup").count(), 1);

    player.play().unwrap();
    player.seek(20.0).unwrap();
    player.add_picture().unwrap();
    let state = player.set_max_height(None).unwrap();
    assert_eq!(state.slots[MASTER].height, Some(1440));
    assert_eq!((state.max_height, state.pictures.len()), (None, 1));
    // Not from the start again.
    assert!(state.playing && state.position > 19.9, "{}", state.position);
    assert_eq!(state.slots[MASTER].track, Some(1));
    let from = state.position;
    let state = wait_for(&player, STREAM_PATIENCE, |s| {
        s.position > from + 1.0 && in_sync(s)
    });
    assert!(in_sync(&state), "{:?}{}", drifts(&state), trace(&player));

    // Back again: the first one is still there.
    let state = player.set_max_height(Some(1080)).unwrap();
    assert_eq!(state.slots[MASTER].height, Some(360));
    assert_eq!(calls().matches("lookup").count(), 2);
    drop(player);
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
#[ignore = "needs mpv and ffmpeg"]
fn a_video_of_a_site_opens_while_the_picture_is_switched_off() {
    let dir = stream_dir("hidden");
    let (ytdl, url) = fake_site(&dir);
    let player = two_outputs(MpvOptions {
        ytdl: Some(ytdl),
        ..options()
    });
    player.set_download_dir(dir.join("videos"));
    player.set_show_video(false).unwrap();
    let state = player.open(MASTER, &url).unwrap();
    assert!(state.slots[MASTER].has_video && !state.show_video);
    // The pool tells how much of it is there while it still arrives.
    assert!(state.pool[0].fetched.is_some_and(|percent| percent < 100));
    player.play().unwrap();
    assert!(player.add_picture().is_err());
    // There again while it plays, and for a further window.
    player.set_show_video(true).unwrap();
    assert_eq!(player.add_picture().unwrap().pictures.len(), 1);
    let state = wait_for(&player, STREAM_PATIENCE, |s| s.position > 1.0);
    assert!(state.playing && state.position > 1.0, "{}", state.position);
    let state = wait_for(&player, STREAM_PATIENCE, |s| s.pool[0].fetched == Some(100));
    assert_eq!(state.pool[0].fetched, Some(100));
    assert!(state.pool[0].file_size > Some(0) && state.pool[0].picture.is_some());
    drop(player);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "needs mpv and ffmpeg"]
fn the_main_output_can_be_emptied_and_filled_again() {
    let film = film("emptied");
    let player = two_outputs(options());
    player.load(MASTER, &film).unwrap();
    player.load(FOLLOWER, &film).unwrap();
    player.add_picture().unwrap();
    player.play().unwrap();
    let state = player.clear(MASTER).unwrap();
    assert!(!state.playing);
    // Its window waits for the next film.
    assert_eq!(state.pictures.len(), 1);
    assert!(state.slots[MASTER].path.is_none() && state.slots[FOLLOWER].path.is_some());
    assert_eq!(state.pool.len(), 1);
    assert!(player.play().is_err());
    player.assign(MASTER, state.pool[0].id, None).unwrap();
    player.play().unwrap();
    let state = wait_for(&player, STREAM_PATIENCE, |s| s.position > 1.0 && in_sync(s));
    assert!(in_sync(&state), "{:?}{}", drifts(&state), trace(&player));
    drop(player);
    let _ = std::fs::remove_file(film);
}

#[test]
#[ignore = "needs mpv and ffmpeg"]
fn the_last_state_comes_back_with_its_film() {
    let film = film("last");
    let dir = stream_dir("last");
    let player = two_outputs(options());
    let last = Last::new(&dir);
    last.restore(&player);
    player.load(MASTER, &film).unwrap();
    player.load(FOLLOWER, &film).unwrap();
    player.set_offset(FOLLOWER, 300.0).unwrap();
    player.seek(12.0).unwrap();
    last.keep(&player);
    drop(player);

    let player = two_outputs(options());
    Last::new(&dir).restore(&player);
    let state = player.state();
    assert!(
        !state.playing && state.notice.is_none(),
        "{:?}",
        state.notice
    );
    assert!((state.position - 12.0).abs() < 0.1, "{}", state.position);
    assert_eq!(
        (state.slots[0].track, state.slots[1].track),
        (Some(1), Some(2))
    );
    player.play().unwrap();
    let state = wait_for(&player, STREAM_PATIENCE, |s| {
        s.position > 13.0 && in_sync(s)
    });
    assert!(in_sync(&state), "{:?}{}", drifts(&state), trace(&player));
    drop(player);
    let _ = std::fs::remove_file(film);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "needs mpv and ffmpeg"]
fn everything_plays_at_the_chosen_speed() {
    let film = film("speed");
    let player = two_outputs(options());
    player.load(MASTER, &film).unwrap();
    player.load(FOLLOWER, &film).unwrap();
    player.set_offset(FOLLOWER, 300.0).unwrap();
    player.add_picture().unwrap();
    player.play().unwrap();
    for speed in [2.0, 0.5] {
        // Changed while it plays.
        assert_eq!(player.set_speed(speed).unwrap().speed, speed);
        let state = wait_for(&player, STREAM_PATIENCE, |s| {
            in_sync(s) && s.pictures[0].drift_ms.is_some_and(|d| d.abs() < 100.0)
        });
        assert!(in_sync(&state), "{:?}{}", drifts(&state), trace(&player));
        // mpv counts sound it has buffered at the new speed at once, though it
        // was made for the old one: its clock jumps before it runs evenly.
        sleep(Duration::from_secs(1));
        let (from, at) = (player.clock(), Instant::now());
        sleep(Duration::from_secs(2));
        let pace = (player.clock().position - from.position) / at.elapsed().as_secs_f64();
        assert!(
            (pace / speed - 1.0).abs() < 0.08,
            "{pace} instead of {speed}"
        );
        let state = wait_for(&player, STREAM_PATIENCE, in_sync);
        assert!(in_sync(&state), "{:?}{}", drifts(&state), trace(&player));
    }
    // It stays over a pause, and for what is loaded next.
    player.pause().unwrap();
    player.load(MASTER, &film).unwrap();
    assert_eq!(player.play().unwrap().speed, 0.5);
    assert!(player.diagnostics()[MASTER].contains("speed=0.5"));
    drop(player);
    let _ = std::fs::remove_file(film);
}

#[cfg(unix)]
#[test]
#[ignore = "needs mpv and ffmpeg"]
fn a_site_that_refuses_is_named_with_its_reason_and_opening_can_be_cancelled() {
    use std::os::unix::fs::PermissionsExt;
    let dir = stream_dir("refused");
    let (ytdl, url) = fake_site(&dir);
    let write = |script: &str| {
        std::fs::write(&ytdl, script).unwrap();
        std::fs::set_permissions(&ytdl, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    let player = two_outputs(MpvOptions {
        ytdl: Some(ytdl.clone()),
        ..options()
    });
    player.set_download_dir(dir.join("videos"));
    write("#!/bin/sh\necho 'ERROR: [site] 1: Too many requests' >&2\nexit 1\n");
    let error = player.open(MASTER, &url).unwrap_err();
    assert!(
        matches!(&error, AppError::SiteFailed(why) if why == "[site] 1: Too many requests"),
        "{error}"
    );
    write("#!/bin/sh\nexec sleep 30\n");
    let started = Instant::now();
    std::thread::scope(|scope| {
        let opening = scope.spawn(|| player.open(MASTER, &url));
        let state = wait_for(&player, Duration::from_secs(5), |s| s.download.is_some());
        assert!(state.download.is_some_and(|download| download.waiting));
        sleep(Duration::from_millis(300));
        player.cancel_download();
        assert!(matches!(opening.join().unwrap(), Err(AppError::Cancelled)));
    });
    assert!(started.elapsed() < Duration::from_secs(8));
    assert!(player.state().slots[MASTER].path.is_none());
    drop(player);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "needs mpv and ffmpeg"]
fn outputs_that_join_a_live_stream_at_different_times_agree() {
    let dir = stream_dir("live");
    let mut ffmpeg = Command::new("ffmpeg");
    live_inputs(&mut ffmpeg);
    let child = hls_args(&mut ffmpeg)
        .args(["-hls_list_size", "8", "-hls_flags", "delete_segments"])
        .arg(dir.join("spur_%v.m3u8"))
        .stdin(Stdio::null())
        .spawn()
        .expect("ffmpeg must be installed for this test");
    let _encoder = Encoder(child);
    let url = format!("{}/master.m3u8", serve(&dir));
    // Wait until a few seconds of every language are there.
    let deadline = Instant::now() + Duration::from_secs(20);
    while !dir.join("spur_24.ts").exists() {
        assert!(Instant::now() < deadline, "the live stream did not start");
        sleep(Duration::from_millis(100));
    }

    let player = two_outputs(options());
    player.open(MASTER, &url).unwrap();
    // The second output joins later and therefore at a later point of the stream.
    sleep(Duration::from_secs(4));
    let state = player.open(FOLLOWER, &url).unwrap();
    assert_ne!(state.slots[MASTER].track, state.slots[FOLLOWER].track);

    player.play().unwrap();
    let state = wait_for(&player, Duration::from_secs(12), in_sync);
    assert!(in_sync(&state), "after play: {:?}", drifts(&state));
    assert!(state.playing);
    let state = wait_for(&player, Duration::from_secs(6), |state| state.live);
    assert!(state.live, "a stream that keeps growing is live");

    sleep(Duration::from_secs(3));
    let later = player.state();
    assert!(in_sync(&later), "a while later: {:?}", drifts(&later));
    assert!(later.position > state.position);
    assert!(later.duration > later.position);
}

#[test]
#[ignore = "needs mpv and ffmpeg"]
fn sources_that_are_not_files_or_streams_are_refused() {
    let player = two_outputs(options());
    for source in ["av://lavfi:sine", "file:///etc/hostname", "edl://x", ""] {
        let error = player.open(MASTER, source).unwrap_err();
        assert!(
            matches!(error, AppError::UnsupportedStream(_) | AppError::BadSource),
            "{source}: {error}"
        );
    }
    // Nothing listens on this port.
    let error = player
        .open(MASTER, "http://127.0.0.1:9/fehlt.m3u8")
        .unwrap_err();
    assert!(matches!(error, AppError::StreamFailed(_)), "{error}");
    assert!(player.state().slots[MASTER].path.is_none());
}

#[test]
fn missing_mpv_is_reported_as_such() {
    let player = two_outputs(MpvOptions {
        binary: PathBuf::from("mpv-das-es-nicht-gibt"),
        extra_args: Vec::new(),
        video_window: None,
        ytdl: None,
    });
    assert!(matches!(player.devices(), Err(AppError::MpvNotFound)));
}
