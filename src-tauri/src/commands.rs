//! Tauri commands: a thin layer over `Player`. They run on the blocking pool
//! because talking to mpv can take a moment.

use std::path::Path;
use std::sync::Arc;

use tauri::{AppHandle, Manager, State};

use crate::error::{AppError, Result};
use crate::files::{self, DirListing};
use crate::http::{Endpoint, Remote, RemoteInfo};
use crate::lang::Lang;
use crate::login::Login;
use crate::mpv::protocol::OutputDevice;
use crate::picture;
use crate::player::{Player, PlayerState};
use crate::settings::Settings;
use crate::setup::Setup;
use crate::waveform::WaveformState;

type Shared<'a> = State<'a, Arc<Player>>;

async fn blocking<T: Send + 'static>(
    player: &Arc<Player>,
    action: impl FnOnce(&Player) -> Result<T> + Send + 'static,
) -> Result<T> {
    let player = Arc::clone(player);
    tauri::async_runtime::spawn_blocking(move || action(&player))
        .await
        .map_err(|e| AppError::Internal(e.to_string()))?
}

#[tauri::command]
pub async fn get_state(player: Shared<'_>) -> Result<PlayerState> {
    Ok(player.state())
}

#[tauri::command]
pub async fn list_devices(player: Shared<'_>) -> Result<Vec<OutputDevice>> {
    blocking(&player, Player::devices).await
}

#[tauri::command]
pub async fn test_device(player: Shared<'_>, name: String, melody: Option<usize>) -> Result<()> {
    blocking(&player, move |p| p.test_device(&name, melody.unwrap_or(0))).await
}

#[tauri::command]
pub async fn load_file(player: Shared<'_>, slot: usize, path: String) -> Result<PlayerState> {
    blocking(&player, move |p| p.open(slot, &path)).await
}

#[tauri::command]
pub async fn clear_slot(player: Shared<'_>, slot: usize) -> Result<PlayerState> {
    blocking(&player, move |p| p.clear(slot)).await
}

#[tauri::command]
pub async fn set_track(player: Shared<'_>, slot: usize, track: i64) -> Result<PlayerState> {
    blocking(&player, move |p| p.set_track(slot, track)).await
}

#[tauri::command]
pub async fn set_device(player: Shared<'_>, slot: usize, device: String) -> Result<PlayerState> {
    blocking(&player, move |p| p.set_device(slot, &device)).await
}

#[tauri::command]
pub async fn set_volume(player: Shared<'_>, slot: usize, volume: f64) -> Result<PlayerState> {
    blocking(&player, move |p| p.set_volume(slot, volume)).await
}

#[tauri::command]
pub async fn set_muted(player: Shared<'_>, slot: usize, muted: bool) -> Result<PlayerState> {
    blocking(&player, move |p| p.set_muted(slot, muted)).await
}

#[tauri::command]
pub async fn set_remote_only(
    player: Shared<'_>,
    slot: usize,
    remote_only: bool,
) -> Result<PlayerState> {
    blocking(&player, move |p| p.set_remote_only(slot, remote_only)).await
}

#[tauri::command]
pub async fn set_offset(player: Shared<'_>, slot: usize, offset_ms: f64) -> Result<PlayerState> {
    blocking(&player, move |p| p.set_offset(slot, offset_ms)).await
}

#[tauri::command]
pub async fn add_slot(player: Shared<'_>, empty: Option<bool>) -> Result<PlayerState> {
    blocking(&player, move |p| p.add_slot(!empty.unwrap_or(false))).await
}

#[tauri::command]
pub async fn remove_slot(player: Shared<'_>, slot: usize) -> Result<PlayerState> {
    blocking(&player, move |p| p.remove_slot(slot)).await
}

#[tauri::command]
pub async fn move_slot(player: Shared<'_>, slot: usize, to: usize) -> Result<PlayerState> {
    blocking(&player, move |p| p.move_slot(slot, to)).await
}

#[tauri::command]
pub async fn set_master(player: Shared<'_>, slot: usize) -> Result<PlayerState> {
    blocking(&player, move |p| p.set_master(slot)).await
}

#[tauri::command]
pub async fn set_slot_name(player: Shared<'_>, slot: usize, name: String) -> Result<PlayerState> {
    blocking(&player, move |p| p.set_name(slot, &name)).await
}

/// The waveform of what an output plays; see `Player::waveform`.
#[tauri::command]
pub fn get_waveform(player: Shared<'_>, slot: usize) -> Result<WaveformState> {
    player.waveform(slot)
}

/// Saves the outputs as they are now to the file the user chose: names,
/// devices, volume, starts and sources. Gives the path written.
#[tauri::command]
pub async fn save_setup(player: Shared<'_>, path: String) -> Result<String> {
    blocking(&player, move |p| {
        let written = p
            .setup()
            .stamped()
            .save(Path::new(&path))
            .map_err(|e| AppError::SaveFailed(e.to_string()))?;
        Ok(written.display().to_string())
    })
    .await
}

/// Sets the outputs up as a saved file says and loads their sources.
#[tauri::command]
pub async fn load_setup(player: Shared<'_>, path: String) -> Result<PlayerState> {
    blocking(&player, move |p| {
        p.apply_setup(&Setup::load(Path::new(&path))?)
    })
    .await
}

#[tauri::command]
pub async fn set_show_video(app: AppHandle, player: Shared<'_>, show: bool) -> Result<PlayerState> {
    let state = blocking(&player, move |p| p.set_show_video(show)).await?;
    remember(&app, |settings| settings.show_video = show)?;
    Ok(state)
}

#[tauri::command]
pub async fn set_show_waveform(
    app: AppHandle,
    player: Shared<'_>,
    show: bool,
) -> Result<PlayerState> {
    let state = blocking(&player, move |p| p.set_show_waveform(show)).await?;
    remember(&app, |settings| settings.show_waveform = show)?;
    Ok(state)
}

/// Allows or forbids browsers on the remote control to play the sound
/// themselves. Only from the window: the remote control cannot grant itself this.
#[tauri::command]
pub async fn set_allow_listening(
    app: AppHandle,
    player: Shared<'_>,
    allow: bool,
) -> Result<PlayerState> {
    let state = blocking(&player, move |p| p.set_allow_listening(allow)).await?;
    remember(&app, |settings| settings.allow_listening = allow)?;
    Ok(state)
}

/// Allows or forbids browsers on the remote control to show the film's
/// picture. Only from the window, like `set_allow_listening`.
#[tauri::command]
pub async fn set_allow_picture(
    app: AppHandle,
    player: Shared<'_>,
    allow: bool,
) -> Result<PlayerState> {
    let state = blocking(&player, move |p| p.set_allow_picture(allow)).await?;
    remember(&app, |settings| settings.allow_picture = allow)?;
    Ok(state)
}

/// Sets the language of the interface, in the window and on the remote control.
#[tauri::command]
pub async fn set_language(
    app: AppHandle,
    player: Shared<'_>,
    language: Lang,
) -> Result<PlayerState> {
    let state = blocking(&player, move |p| p.set_language(language)).await?;
    remember(&app, |settings| settings.language = language)?;
    Ok(state)
}

/// Saves a changed setting for the next start.
fn remember(app: &AppHandle, change: impl FnOnce(&mut Settings)) -> Result<()> {
    let Ok(dir) = app.path().app_config_dir() else {
        return Ok(());
    };
    Settings::update(&dir, change).map_err(|e| AppError::SettingsNotSaved(e.to_string()))
}

#[tauri::command]
pub async fn play(player: Shared<'_>) -> Result<PlayerState> {
    blocking(&player, Player::play).await
}

#[tauri::command]
pub async fn pause(player: Shared<'_>) -> Result<PlayerState> {
    blocking(&player, Player::pause).await
}

#[tauri::command]
pub async fn stop(player: Shared<'_>) -> Result<PlayerState> {
    blocking(&player, Player::stop).await
}

#[tauri::command]
pub async fn seek(player: Shared<'_>, seconds: f64) -> Result<PlayerState> {
    blocking(&player, move |p| p.seek(seconds)).await
}

#[tauri::command]
pub async fn add_picture(player: Shared<'_>) -> Result<PlayerState> {
    blocking(&player, |p| p.add_picture()).await
}

#[tauri::command]
pub async fn remove_picture(player: Shared<'_>, id: u32) -> Result<PlayerState> {
    blocking(&player, move |p| p.remove_picture(id)).await
}

#[tauri::command]
pub async fn reset(player: Shared<'_>) -> Result<PlayerState> {
    blocking(&player, |p| p.reset()).await
}

#[tauri::command]
pub async fn skip(player: Shared<'_>, seconds: f64) -> Result<PlayerState> {
    blocking(&player, move |p| p.skip(seconds)).await
}

#[tauri::command]
pub async fn set_general_volume(player: Shared<'_>, volume: f64) -> Result<PlayerState> {
    blocking(&player, move |p| p.set_general_volume(volume)).await
}

#[tauri::command]
pub async fn list_dir(path: Option<String>) -> Result<DirListing> {
    files::list_dir(path.as_deref().map(std::path::Path::new))
}

/// Whether the picture is shown inside the app window.
#[tauri::command]
pub fn picture_embedded() -> bool {
    picture::embedded()
}

/// Whether the picture is in a window of its own right now.
#[tauri::command]
pub fn picture_detached() -> bool {
    picture::detached()
}

/// Moves the picture into a window of its own, for a projector, or back.
#[tauri::command]
pub fn set_picture_detached(app: AppHandle, detached: bool) {
    picture::set_detached(&app, detached);
}

/// Lays the picture over this part of the web UI; an empty place hides it.
#[tauri::command]
pub fn set_picture_rect(app: AppHandle, rect: picture::Rect) {
    picture::place(&app, rect);
}

#[tauri::command]
pub async fn get_remote(remote: State<'_, Arc<Remote>>) -> Result<RemoteInfo> {
    Ok(remote.info())
}

/// Opens the remote control in this machine's browser. Only the addresses the
/// app itself shows are opened, never one the web UI made up.
#[tauri::command]
pub async fn open_remote(remote: State<'_, Arc<Remote>>, url: String) -> Result<()> {
    if !remote.info().urls.contains(&url) {
        return Err(AppError::OpenFailed(url));
    }
    tauri_plugin_opener::open_url(&url, None::<&str>)
        .map_err(|error| AppError::OpenFailed(error.to_string()))
}

/// Switches the remote control on or off and remembers the choice.
#[tauri::command]
pub async fn set_remote(
    app: AppHandle,
    remote: State<'_, Arc<Remote>>,
    enabled: bool,
) -> Result<RemoteInfo> {
    let info = remote.set_enabled(enabled);
    remember(&app, |settings| settings.remote_enabled = info.enabled)?;
    Ok(info)
}

/// Sets the address and port the remote control listens on and remembers them.
#[tauri::command]
pub async fn set_remote_endpoint(
    app: AppHandle,
    remote: State<'_, Arc<Remote>>,
    address: String,
    port: u32,
) -> Result<RemoteInfo> {
    let endpoint = Endpoint::parse(&address, port)?.with_https(remote.info().https);
    let info = remote.set_endpoint(endpoint);
    // What is saved is what applies now, which is the old choice if the new one failed.
    remember(&app, |settings| {
        settings.remote_address = info.address.clone();
        settings.remote_port = info.port;
    })?;
    Ok(info)
}

/// Switches the encryption of the remote control on or off and remembers it.
#[tauri::command]
pub async fn set_remote_https(
    app: AppHandle,
    remote: State<'_, Arc<Remote>>,
    https: bool,
) -> Result<RemoteInfo> {
    let info = remote.set_https(https);
    remember(&app, |settings| settings.remote_https = info.https)?;
    Ok(info)
}

/// Switches the login of the remote control on or off. With a password, name
/// and password are set anew; without one those set before apply again.
#[tauri::command]
pub async fn set_remote_login(
    app: AppHandle,
    remote: State<'_, Arc<Remote>>,
    enabled: bool,
    user: Option<String>,
    password: Option<String>,
) -> Result<RemoteInfo> {
    let mut login = match password {
        Some(password) => Login::new(user.as_deref().unwrap_or_default(), &password)?,
        None => remote.login(),
    };
    if enabled && !login.is_set() {
        return Err(AppError::BadLogin);
    }
    login.enabled = enabled;
    let info = remote.set_login(login.clone());
    remember(&app, |settings| {
        settings.remote_login = login.enabled;
        settings.remote_user = login.user;
        settings.remote_password_hash = login.password_hash;
    })?;
    Ok(info)
}
