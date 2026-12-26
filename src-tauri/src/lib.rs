pub mod commands;
pub mod downloads;
pub mod error;
pub mod files;
pub mod growing;
pub mod http;
pub mod lang;
pub mod last;
mod links;
pub mod listen;
pub mod log;
pub mod login;
pub mod mpv;
pub mod picture;
#[cfg(target_os = "linux")]
mod picture_window;
pub mod player;
pub mod pool;
pub mod settings;
pub mod setup;
pub mod source;
pub mod sync;
pub mod throttle;
pub mod tls;
pub mod tools;
pub mod updates;
pub mod waveform;
pub mod ytdl;

use std::sync::{Arc, OnceLock};

use tauri::{Manager, RunEvent};

use http::{Assets, Endpoint, Remote};
use last::Last;
use login::Login;
use player::{MpvOptions, Player};
use settings::Settings;

/// Frees the network port and ends every mpv, before the app itself ends.
pub(crate) fn shut_down(app: &tauri::AppHandle) {
    app.state::<Arc<Remote>>().set_enabled(false);
    let player = app.state::<Arc<Player>>();
    if let Some(last) = app.try_state::<Arc<Last>>() {
        last.finish(&player);
    }
    player.shutdown();
}

fn start() -> Result<(), Box<dyn std::error::Error>> {
    let player = Arc::new(Player::new(MpvOptions::default())?);
    // mpv runs as separate processes; they must not outlive the app, also when
    // it is ended from outside (Ctrl+C, logout, `kill`).
    let on_signal = Arc::clone(&player);
    let kept: Arc<OnceLock<Arc<Last>>> = Arc::default();
    let to_keep = Arc::clone(&kept);
    ctrlc::set_handler(move || {
        if let Some(last) = to_keep.get() {
            last.finish(&on_signal);
        }
        on_signal.shutdown();
        std::process::exit(0);
    })?;
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(Arc::clone(&player))
        .invoke_handler(tauri::generate_handler![
            commands::get_state,
            commands::list_devices,
            commands::test_device,
            commands::load_file,
            commands::clear_slot,
            commands::set_track,
            commands::set_device,
            commands::set_volume,
            commands::set_muted,
            commands::set_remote_only,
            commands::set_offset,
            commands::add_slot,
            commands::remove_slot,
            commands::move_slot,
            commands::set_master,
            commands::set_slot_name,
            commands::get_waveform,
            commands::save_setup,
            commands::load_setup,
            commands::set_show_video,
            commands::set_show_waveform,
            commands::set_language,
            commands::set_allow_listening,
            commands::set_allow_picture,
            commands::set_allow_control,
            commands::set_allow_upload,
            commands::set_max_upload,
            commands::set_speed,
            commands::set_max_height,
            commands::set_max_sound,
            commands::add_to_pool,
            commands::remove_from_pool,
            commands::set_queue,
            commands::next_title,
            commands::retry_pool_item,
            commands::get_pool_waveform,
            commands::set_clip,
            commands::set_gain,
            commands::playlist,
            commands::assign_from_pool,
            commands::cancel_download,
            commands::get_log,
            commands::log_from_window,
            commands::export_log,
            commands::play,
            commands::pause,
            commands::stop,
            commands::seek,
            commands::skip,
            commands::reset,
            commands::tools,
            commands::check_tools,
            commands::tool_options,
            commands::set_tool_options,
            commands::fetch_ytdlp,
            commands::fetch_mpv,
            commands::app_info,
            commands::check_update,
            commands::install_update,
            commands::set_check_updates,
            commands::set_preview_updates,
            commands::open_project,
            commands::open_protected,
            commands::remove_ytdlp,
            commands::remove_mpv,
            commands::own_tool,
            commands::set_tool_origin,
            commands::add_picture,
            commands::remove_picture,
            commands::set_general_volume,
            commands::list_dir,
            commands::picture_embedded,
            commands::set_picture_rect,
            commands::picture_detached,
            commands::set_picture_detached,
            commands::toggle_picture_fullscreen,
            commands::fill_screen_with_picture,
            commands::get_remote,
            commands::set_remote,
            commands::set_remote_endpoint,
            commands::set_remote_https,
            commands::set_remote_certificate,
            commands::set_remote_login,
            commands::open_remote,
        ])
        .setup(move |app| {
            adopt_old_folders(app.handle());
            if let Ok(dir) = app.path().app_data_dir() {
                log::set_dir(&dir.join("logs"));
            }
            log::info(
                "app",
                format!("version {} has started", app.package_info().version),
            );
            // The remote control serves the UI files bundled into the app.
            let handle = app.handle().clone();
            let assets: Assets = Arc::new(move |path: &str| {
                let asset = handle.asset_resolver().get(path.to_string())?;
                Some((asset.bytes, asset.mime_type))
            });
            let settings = app
                .path()
                .app_config_dir()
                .map(|dir| Settings::load(&dir))
                .unwrap_or_default();
            // A damaged entry falls back to all addresses and the usual port.
            let endpoint = Endpoint::parse(&settings.remote_address, settings.remote_port.into())
                .unwrap_or_default()
                .with_https(settings.remote_https);
            let login = Login {
                enabled: settings.remote_login,
                user: settings.remote_user,
                password_hash: settings.remote_password_hash,
            };
            let mut remote = Remote::new(Arc::clone(&player), assets, endpoint, login);
            if let Ok(dir) = app.path().app_config_dir() {
                remote.set_certificate_dir(dir);
            }
            if let Some(certificate) = settings.remote_certificate_file {
                remote.use_certificate(tls::Source::Files {
                    certificate: certificate.into(),
                    key: settings.remote_key_file.map(Into::into),
                });
            }
            let remote = Arc::new(remote);
            if settings.remote_enabled {
                remote.set_enabled(true);
            }
            if let Ok(dir) = app.path().app_data_dir() {
                let dir = dir.join("tools");
                player.set_binary(tools::mpv_in_use(Some(&dir), &settings.programs.mpv).0);
                player.set_ytdl(tools::ytdl_in_use(Some(&dir), &settings.programs.ytdlp).0);
            }
            if let Ok(dir) = app.path().app_data_dir()
                && let Err(error) = player.set_upload_dir(dir.join("uploads"))
            {
                log::warning("pool", error.message(lang::Lang::En));
            }
            if let Ok(dir) = app.path().app_cache_dir() {
                player.set_cache_dir(dir.join("waveforms"));
                player.set_listen_dir(dir.join("listen"));
                player.set_picture_dir(dir.join("pictures"));
                player.set_kept_videos(settings.kept_videos);
                player.set_download_dir(dir.join("downloads"));
            }
            let _ = player.set_allow_listening(settings.allow_listening);
            let _ = player.set_allow_picture(settings.allow_picture);
            let _ = player.set_allow_control(settings.allow_control);
            let _ = player.set_allow_upload(settings.allow_upload);
            let _ = player.set_max_upload(settings.max_upload);
            throttle::set_limit(settings.transfer_limit);
            ytdl::set_javascript(&settings.ytdlp_runtime, settings.ytdlp_scripts);
            ytdl::set(&settings.ytdlp_cookies, &settings.ytdlp_args);
            player.set_extra_args(ytdl::split(&settings.mpv_args));
            let _ = player.set_max_height(settings.max_height);
            let _ = player.set_max_sound(settings.max_sound);
            let _ = player.set_language(settings.language);
            if settings.show_waveform {
                let _ = player.set_show_waveform(true);
            }
            if !settings.show_video {
                // Nothing is loaded yet, so this only sets the choice.
                let _ = player.set_show_video(false);
            }
            app.manage(remote);
            if let Some(window) = app.get_webview_window("main") {
                picture::embed(&window, &player);
            }
            // Last, because it loads into all of the above.
            if let Ok(dir) = app.path().app_data_dir() {
                let last = Arc::new(Last::new(&dir));
                last.follow(&player);
                // Cannot be set twice.
                let _ = kept.set(Arc::clone(&last));
                app.manage(last);
            }
            Ok(())
        })
        .build(tauri::generate_context!())?;
    app.run(|handle, event| {
        if let RunEvent::Exit = event {
            shut_down(handle);
        }
    });
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    picture::prepare();
    let print = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        log::error("app", format!("crashed: {panic}"));
        print(panic);
    }));
    if let Err(error) = start() {
        eprintln!("Video Audio Sync Route konnte nicht gestartet werden: {error}");
        std::process::exit(1);
    }
}

/// What the app's folders were named up to version 1.5.
const OLD_IDENTIFIER: &str = "de.keksgauner.audiosyncroute";

/// Moves what an older version kept under its old name to where it is looked
/// for now: settings, fetched programs, the last state, the cache. What is
/// there already under the new name stays.
fn adopt_old_folders(app: &tauri::AppHandle) {
    let paths = app.path();
    let folders = [
        paths.app_config_dir(),
        paths.app_data_dir(),
        paths.app_local_data_dir(),
        paths.app_cache_dir(),
    ];
    for new in folders.into_iter().flatten() {
        adopt(&new.with_file_name(OLD_IDENTIFIER), &new);
    }
}

/// Moves the contents of `old` into `new`, but for names `new` already has.
fn adopt(old: &std::path::Path, new: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(old) else {
        return;
    };
    if std::fs::create_dir_all(new).is_err() {
        return;
    }
    for entry in entries.flatten() {
        let target = new.join(entry.file_name());
        if !target.exists() {
            let _ = std::fs::rename(entry.path(), target);
        }
    }
    // Only goes if nothing was left behind.
    let _ = std::fs::remove_dir(old);
}

#[cfg(test)]
mod tests {
    use super::adopt;
    use std::fs;

    #[test]
    fn the_old_folder_moves_over_without_replacing_anything() {
        let dir =
            std::env::temp_dir().join(format!("audio-sync-route-adopt-{}", std::process::id()));
        let (old, new) = (dir.join("old"), dir.join("new"));
        fs::create_dir_all(old.join("tools")).unwrap();
        fs::create_dir_all(&new).unwrap();
        fs::write(old.join("settings.json"), "old").unwrap();
        fs::write(old.join("tools").join("yt-dlp"), "x").unwrap();
        fs::write(old.join("last.asproj"), "old").unwrap();
        fs::write(new.join("last.asproj"), "new").unwrap();
        adopt(&old, &new);
        assert_eq!(
            fs::read_to_string(new.join("settings.json")).unwrap(),
            "old"
        );
        assert!(new.join("tools").join("yt-dlp").is_file());
        assert_eq!(fs::read_to_string(new.join("last.asproj")).unwrap(), "new");
        // What was not taken stays where it was.
        assert!(old.join("last.asproj").is_file());
        // Without an old folder nothing happens.
        adopt(&dir.join("none"), &new);
        fs::remove_dir_all(dir).unwrap();
    }
}
