pub mod commands;
pub mod error;
pub mod files;
pub mod http;
pub mod lang;
mod links;
pub mod listen;
pub mod login;
pub mod mpv;
pub mod picture;
#[cfg(target_os = "linux")]
mod picture_window;
pub mod player;
pub mod settings;
pub mod setup;
pub mod source;
pub mod sync;
pub mod tls;
pub mod tools;
pub mod updates;
pub mod waveform;

use std::sync::Arc;

use tauri::{Manager, RunEvent};

use http::{Assets, Endpoint, Remote};
use login::Login;
use player::{MpvOptions, Player};
use settings::Settings;

/// Frees the network port and ends every mpv, before the app itself ends.
pub(crate) fn shut_down(app: &tauri::AppHandle) {
    app.state::<Arc<Remote>>().set_enabled(false);
    app.state::<Arc<Player>>().shutdown();
}

fn start() -> Result<(), Box<dyn std::error::Error>> {
    let player = Arc::new(Player::new(MpvOptions::default())?);
    // mpv runs as separate processes; they must not outlive the app, also when
    // it is ended from outside (Ctrl+C, logout, `kill`).
    let on_signal = Arc::clone(&player);
    ctrlc::set_handler(move || {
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
            commands::play,
            commands::pause,
            commands::stop,
            commands::seek,
            commands::skip,
            commands::reset,
            commands::tools,
            commands::fetch_ytdlp,
            commands::fetch_mpv,
            commands::app_info,
            commands::check_update,
            commands::install_update,
            commands::set_check_updates,
            commands::open_project,
            commands::remove_ytdlp,
            commands::add_picture,
            commands::remove_picture,
            commands::set_general_volume,
            commands::list_dir,
            commands::picture_embedded,
            commands::set_picture_rect,
            commands::picture_detached,
            commands::set_picture_detached,
            commands::get_remote,
            commands::set_remote,
            commands::set_remote_endpoint,
            commands::set_remote_https,
            commands::set_remote_certificate,
            commands::set_remote_login,
            commands::open_remote,
        ])
        .setup(move |app| {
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
                // What the app fetched itself wins over any other.
                let dir = dir.join("tools");
                player.set_binary(tools::mpv_in_use(Some(&dir)));
                player.set_ytdl(tools::ytdl_in_use(Some(&dir), &player.binary()));
            }
            if let Ok(dir) = app.path().app_cache_dir() {
                player.set_cache_dir(dir.join("waveforms"));
                player.set_listen_dir(dir.join("listen"));
                player.set_picture_dir(dir.join("pictures"));
            }
            let _ = player.set_allow_listening(settings.allow_listening);
            let _ = player.set_allow_picture(settings.allow_picture);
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
    if let Err(error) = start() {
        eprintln!("Video Audio Sync Route konnte nicht gestartet werden: {error}");
        std::process::exit(1);
    }
}
