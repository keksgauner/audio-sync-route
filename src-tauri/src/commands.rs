//! Tauri commands: a thin layer over `Player`. They run on the blocking pool
//! because talking to mpv can take a moment.

use std::path::Path;
use std::sync::Arc;

use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};

use crate::error::{AppError, Result};
use crate::files::{self, DirListing};
use crate::http::{Endpoint, Remote, RemoteInfo};
use crate::lang::Lang;
use crate::log;
use crate::login::Login;
use crate::mpv::protocol::OutputDevice;
use crate::picture;
use crate::player::{Player, PlayerState};
use crate::settings::Settings;
use crate::setup::Setup;
use crate::tls;
use crate::tools::{self, Choice, Origin, Programs, Tools};
use crate::updates::{self, Update};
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

/// Allows or forbids browsers on the remote control to steer playback. Only
/// from the window: the computer has the last word.
#[tauri::command]
pub async fn set_allow_control(
    app: AppHandle,
    player: Shared<'_>,
    allow: bool,
) -> Result<PlayerState> {
    let state = blocking(&player, move |p| p.set_allow_control(allow)).await?;
    remember(&app, |settings| settings.allow_control = allow)?;
    Ok(state)
}

/// How fast everything plays; 1 is normal.
#[tauri::command]
pub async fn set_speed(player: Shared<'_>, speed: f64) -> Result<PlayerState> {
    blocking(&player, move |p| p.set_speed(speed)).await
}

#[tauri::command]
pub fn set_max_sound(
    app: AppHandle,
    player: State<'_, Arc<Player>>,
    max_sound: Option<u32>,
) -> Result<PlayerState> {
    let state = player.set_max_sound(max_sound)?;
    remember(&app, |settings| settings.max_sound = state.max_sound)?;
    Ok(state)
}

/// The most lines the picture of a fetched video may have; `None` for the best.
#[tauri::command]
pub async fn set_max_height(
    app: AppHandle,
    player: Shared<'_>,
    max_height: Option<u32>,
) -> Result<PlayerState> {
    let state = blocking(&player, move |p| p.set_max_height(max_height)).await?;
    remember(&app, |settings| settings.max_height = state.max_height)?;
    Ok(state)
}

/// The largest file a browser may send, in GB; 0 for any size.
#[tauri::command]
pub async fn set_max_upload(
    app: AppHandle,
    player: Shared<'_>,
    gigabytes: u32,
) -> Result<PlayerState> {
    let state = blocking(&player, move |p| p.set_max_upload(gigabytes)).await?;
    remember(&app, |settings| settings.max_upload = gigabytes)?;
    Ok(state)
}

/// Allows or forbids browsers on the remote control to send files.
#[tauri::command]
pub async fn set_allow_upload(
    app: AppHandle,
    player: Shared<'_>,
    allow: bool,
) -> Result<PlayerState> {
    let state = blocking(&player, move |p| p.set_allow_upload(allow)).await?;
    remember(&app, |settings| settings.allow_upload = allow)?;
    Ok(state)
}

/// Adds files and stream addresses to the pool.
#[tauri::command]
pub async fn add_to_pool(player: Shared<'_>, sources: Vec<String>) -> Result<PlayerState> {
    blocking(&player, move |p| p.add_to_pool(&sources)).await
}

#[tauri::command]
pub async fn remove_from_pool(player: Shared<'_>, item: u32) -> Result<PlayerState> {
    blocking(&player, move |p| p.remove_from_pool(item)).await
}

/// The addresses of the videos in a playlist; empty for anything else.
#[tauri::command]
pub async fn playlist(player: Shared<'_>, address: String, limit: usize) -> Result<Vec<String>> {
    let player = Arc::clone(&player);
    off_the_window(move || player.playlist(&address, limit.clamp(1, 200))).await
}

/// Has an entry of the pool play louder or quieter by `gain` dB.
#[tauri::command]
pub async fn set_gain(player: Shared<'_>, item: u32, gain: f64) -> Result<PlayerState> {
    blocking(&player, move |p| p.set_gain(item, gain)).await
}

/// Cuts an entry of the pool to the part from `start` to `end`, in seconds.
#[tauri::command]
pub async fn set_clip(
    player: Shared<'_>,
    item: u32,
    start: Option<f64>,
    end: Option<f64>,
) -> Result<PlayerState> {
    blocking(&player, move |p| p.set_clip(item, start, end)).await
}

/// Sets which entries of the pool play after the current title, in order.
#[tauri::command]
pub async fn set_queue(player: Shared<'_>, items: Vec<u32>) -> Result<PlayerState> {
    blocking(&player, move |p| p.set_queue(items)).await
}

/// Goes on with the next title of the queue now.
#[tauri::command]
pub async fn next_title(player: Shared<'_>) -> Result<PlayerState> {
    blocking(&player, Player::next).await
}

/// Tries an entry of the pool again that failed or broke off.
#[tauri::command]
pub async fn retry_pool_item(player: Shared<'_>, item: u32) -> Result<PlayerState> {
    blocking(&player, move |p| p.retry(item)).await
}

/// The waveform of an entry of the pool; see `Player::pool_waveform`.
#[tauri::command]
pub fn get_pool_waveform(player: Shared<'_>, item: u32) -> Result<WaveformState> {
    player.pool_waveform(item)
}

/// Lets an output play an entry of the pool.
#[tauri::command]
pub async fn assign_from_pool(
    player: Shared<'_>,
    slot: usize,
    item: u32,
    track: Option<i64>,
) -> Result<PlayerState> {
    blocking(&player, move |p| p.assign(slot, item, track)).await
}

/// Gives up opening a video that is still being fetched.
#[tauri::command]
pub fn cancel_download(player: Shared<'_>) -> PlayerState {
    player.cancel_download();
    player.state()
}

/// The log's entries after the one with the number `after`.
#[tauri::command]
pub fn get_log(after: u64) -> Vec<log::Entry> {
    log::since(after)
}

/// Something went wrong in the window itself.
#[tauri::command]
pub fn log_from_window(text: String) {
    log::error("window", text);
}

/// Writes the log to the file the user chose, with what is known about the
/// app and what the players report right now. Gives the path written.
#[tauri::command]
pub async fn export_log(app: AppHandle, player: Shared<'_>, path: String) -> Result<String> {
    let dir = tools_dir(&app);
    let programs = settings_of(&app).programs;
    let version = app.package_info().version.to_string();
    blocking(&player, move |p| {
        let tools = tools::look(dir.as_deref(), &programs);
        let or_missing = |tool: tools::Tool| tool.version.unwrap_or("missing".to_string());
        let mut head = vec![
            format!("Video Audio Sync Route {version}"),
            format!(
                "System: {} {}",
                std::env::consts::OS,
                std::env::consts::ARCH
            ),
            format!(
                "Desktop: {} {}, picture in the window: {}, detached: {}",
                std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(),
                std::env::var("XDG_SESSION_TYPE").unwrap_or_default(),
                picture::embedded(),
                picture::detached()
            ),
            format!("mpv: {}", or_missing(tools.mpv)),
            format!("yt-dlp: {}", or_missing(tools.ytdlp)),
        ];
        head.extend(p.diagnostics());
        let path = Path::new(&path);
        let path = if path.extension().is_some() {
            path.to_path_buf()
        } else {
            path.with_extension("txt")
        };
        std::fs::write(&path, log::export(&head.join("\n")))
            .map_err(|error| AppError::SaveFailed(error.to_string()))?;
        Ok(path.display().to_string())
    })
    .await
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

/// The folder for programs the app fetched itself.
fn tools_dir(app: &AppHandle) -> Option<std::path::PathBuf> {
    app.path().app_data_dir().ok().map(|dir| dir.join("tools"))
}

/// Starting and fetching programs takes a while; the window must not wait.
async fn off_the_window<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| AppError::Internal(error.to_string()))?
}

/// Which of the programs the app relies on are there. Only in the window:
/// installing programs is nothing for a remote control.
#[tauri::command]
pub async fn tools(app: AppHandle) -> Result<Tools> {
    let dir = tools_dir(&app);
    let programs = settings_of(&app).programs;
    off_the_window(move || Ok(tools::look(dir.as_deref(), &programs))).await
}

/// Changes something about the programs, keeps the choice and uses it for
/// everything loaded from now on.
async fn change_programs(
    app: AppHandle,
    player: Shared<'_>,
    change: impl FnOnce(&std::path::Path, &mut Programs) -> Result<()> + Send + 'static,
) -> Result<Tools> {
    let dir = tools_dir(&app).ok_or_else(|| AppError::Internal("no data folder".to_string()))?;
    let player = Arc::clone(&player);
    off_the_window(move || {
        let mut programs = settings_of(&app).programs;
        change(&dir, &mut programs)?;
        remember(&app, |settings| settings.programs = programs.clone())?;
        player.set_binary(tools::mpv_in_use(Some(&dir), &programs.mpv).0);
        player.set_ytdl(tools::ytdl_in_use(Some(&dir), &programs.ytdlp).0);
        Ok(tools::look(Some(&dir), &programs))
    })
    .await
}

/// The choice for the program `name`: `mpv` or `ytdlp`.
fn choice_for<'a>(programs: &'a mut Programs, name: &str) -> Result<&'a mut Choice> {
    match name {
        "mpv" => Ok(&mut programs.mpv),
        "ytdlp" => Ok(&mut programs.ytdlp),
        _ => Err(AppError::NoDownload),
    }
}

/// Which `mpv` or `ytdlp` runs: the fetched one, the user's own or the computer's.
#[tauri::command]
pub async fn set_tool_origin(
    app: AppHandle,
    player: Shared<'_>,
    name: String,
    origin: Origin,
) -> Result<Tools> {
    change_programs(app, player, move |_, programs| {
        choice_for(programs, &name)?.origin = Some(origin);
        Ok(())
    })
    .await
}

/// What the user set for the programs: whose cookies yt-dlp takes, and
/// further arguments for it and for mpv.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolOptions {
    pub ytdlp_cookies: String,
    /// Empty for whatever runtime is there.
    pub ytdlp_runtime: String,
    pub ytdlp_scripts: bool,
    /// How many fetched videos are kept that nothing uses any more.
    pub kept_videos: usize,
    /// The most Mbit/s downloads and browsers may take; 0 for no limit.
    pub transfer_limit: u32,
    pub ytdlp_args: String,
    pub mpv_args: String,
    /// The browsers cookies can be taken from.
    #[serde(default, skip_deserializing)]
    pub browsers: Vec<String>,
}

/// Desktop only, as everything about the programs.
#[tauri::command]
pub fn tool_options(app: AppHandle) -> ToolOptions {
    let settings = settings_of(&app);
    ToolOptions {
        ytdlp_cookies: settings.ytdlp_cookies,
        ytdlp_runtime: settings.ytdlp_runtime,
        ytdlp_scripts: settings.ytdlp_scripts,
        kept_videos: settings.kept_videos,
        transfer_limit: settings.transfer_limit,
        ytdlp_args: settings.ytdlp_args,
        mpv_args: settings.mpv_args,
        browsers: crate::ytdl::BROWSERS.map(str::to_string).to_vec(),
    }
}

/// Applies to what is opened from now on.
#[tauri::command]
pub fn set_tool_options(
    app: AppHandle,
    player: Shared<'_>,
    options: ToolOptions,
) -> Result<ToolOptions> {
    let cookies = if crate::ytdl::BROWSERS.contains(&options.ytdlp_cookies.as_str()) {
        options.ytdlp_cookies
    } else {
        String::new()
    };
    crate::ytdl::set(&cookies, &options.ytdlp_args);
    let runtime = if crate::ytdl::RUNTIMES.contains(&options.ytdlp_runtime.as_str()) {
        options.ytdlp_runtime
    } else {
        String::new()
    };
    crate::ytdl::set_javascript(&runtime, options.ytdlp_scripts);
    player.set_kept_videos(options.kept_videos);
    crate::throttle::set_limit(options.transfer_limit);
    player.set_extra_args(crate::ytdl::split(&options.mpv_args));
    remember(&app, |settings| {
        settings.ytdlp_cookies = cookies;
        settings.ytdlp_runtime = runtime;
        settings.ytdlp_scripts = options.ytdlp_scripts;
        settings.kept_videos = options.kept_videos;
        settings.transfer_limit = options.transfer_limit;
        settings.ytdlp_args = options.ytdlp_args;
        settings.mpv_args = options.mpv_args;
    })?;
    Ok(tool_options(app))
}

/// Asks whether newer versions of the programs are out. Nothing is fetched.
#[tauri::command]
pub async fn check_tools(app: AppHandle) -> Result<tools::News> {
    let dir = tools_dir(&app);
    let programs = settings_of(&app).programs;
    off_the_window(move || {
        let dir = dir.as_deref();
        tools::check(dir, &tools::look(dir, &programs))
    })
    .await
}

/// Fetches the newest yt-dlp; outputs loaded from now on use it.
#[tauri::command]
pub async fn fetch_ytdlp(app: AppHandle, player: Shared<'_>) -> Result<Tools> {
    change_programs(app, player, |dir, programs| {
        tools::fetch_ytdl(dir)?;
        programs.ytdlp.origin = Some(Origin::App);
        Ok(())
    })
    .await
}

/// Fetches mpv; sources loaded from now on are played with it.
#[tauri::command]
pub async fn fetch_mpv(app: AppHandle, player: Shared<'_>) -> Result<Tools> {
    change_programs(app, player, |dir, programs| {
        tools::fetch_mpv(dir)?;
        programs.mpv.origin = Some(Origin::App);
        Ok(())
    })
    .await
}

/// What the window shows about the app itself.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    /// Whether the app asks at its start if a newer version is out.
    pub check_updates: bool,
    /// Whether it is also offered previews.
    pub preview_updates: bool,
    /// The project's page.
    pub project: String,
}

fn settings_of(app: &AppHandle) -> Settings {
    app.path()
        .app_config_dir()
        .map(|dir| Settings::load(&dir))
        .unwrap_or_default()
}

#[tauri::command]
pub fn app_info(app: AppHandle) -> AppInfo {
    let settings = settings_of(&app);
    AppInfo {
        version: app.package_info().version.to_string(),
        check_updates: settings.check_updates,
        preview_updates: settings.preview_updates,
        project: updates::PROJECT.to_string(),
    }
}

/// Asks whether a newer version has been released. Nothing is installed.
#[tauri::command]
pub async fn check_update(app: AppHandle) -> Result<Update> {
    let current = app.package_info().version.clone();
    let previews = settings_of(&app).preview_updates;
    off_the_window(move || updates::check(&current, previews)).await
}

/// Installs the newest version and starts it. `progress` gets the percentage
/// downloaded. Only comes back if something went wrong.
#[tauri::command]
pub async fn install_update(app: AppHandle, progress: Channel<u8>) -> Result<()> {
    let ending = app.clone();
    let current = app.package_info().version.clone();
    let previews = settings_of(&app).preview_updates;
    // Asked again, so that it is the newest one also after a long wait.
    let update = off_the_window(move || updates::check(&current, previews)).await?;
    updates::install(
        &app,
        &update,
        // The window only misses a step of the display.
        move |percent| drop(progress.send(percent)),
        move || crate::shut_down(&ending),
    )
    .await?;
    app.request_restart();
    Ok(())
}

/// Whether the app asks at its start if a newer version is out.
#[tauri::command]
pub fn set_check_updates(app: AppHandle, check: bool) -> Result<AppInfo> {
    remember(&app, |settings| settings.check_updates = check)?;
    Ok(app_info(app))
}

/// Whether previews are offered too.
#[tauri::command]
pub fn set_preview_updates(app: AppHandle, previews: bool) -> Result<AppInfo> {
    remember(&app, |settings| settings.preview_updates = previews)?;
    Ok(app_info(app))
}

/// Opens the project's page, or the page of a release there, in the browser.
#[tauri::command]
pub async fn open_project(url: Option<String>) -> Result<()> {
    let url = url
        .filter(|url| url.starts_with(updates::PROJECT))
        .unwrap_or_else(|| updates::PROJECT.to_string());
    tauri_plugin_opener::open_url(&url, None::<&str>)
        .map_err(|error| AppError::OpenFailed(error.to_string()))
}

/// Uses the user's own program file as `mpv` or `ytdlp`. It stays where it is.
#[tauri::command]
pub async fn own_tool(
    app: AppHandle,
    player: Shared<'_>,
    name: String,
    path: String,
) -> Result<Tools> {
    change_programs(app, player, move |_, programs| {
        *choice_for(programs, &name)? = tools::own(std::path::Path::new(&path))?;
        Ok(())
    })
    .await
}

/// Removes the mpv the app fetched. Without another mpv
/// nothing plays until it is fetched again.
#[tauri::command]
pub async fn remove_mpv(app: AppHandle, player: Shared<'_>) -> Result<Tools> {
    change_programs(app, player, |dir, programs| {
        tools::remove_mpv(dir)?;
        programs.mpv.origin = None;
        Ok(())
    })
    .await
}

/// Removes the yt-dlp the app fetched.
#[tauri::command]
pub async fn remove_ytdlp(app: AppHandle, player: Shared<'_>) -> Result<Tools> {
    change_programs(app, player, |dir, programs| {
        tools::remove_ytdl(dir)?;
        programs.ytdlp.origin = None;
        Ok(())
    })
    .await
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

/// Fills the app's screen with the picture; left again, it is back in the app.
#[tauri::command]
pub fn fill_screen_with_picture(app: AppHandle) {
    picture::fill_screen(&app);
}

/// Full screen of the picture's own window on Windows: on or off, or off only.
#[tauri::command]
pub fn toggle_picture_fullscreen(app: AppHandle, only_leave: bool) {
    picture::toggle_fullscreen(&app, only_leave);
}

/// Lays the picture over this part of the web UI; an empty place hides it.
#[tauri::command]
pub fn set_picture_rect(app: AppHandle, rect: picture::Rect) {
    picture::place(&app, rect);
}

/// Opens what the app turned away as copy-protected in the browser, and no
/// other address.
#[tauri::command]
pub async fn open_protected(player: State<'_, Arc<Player>>, url: String) -> Result<()> {
    if !player.is_protected(&url) {
        return Err(AppError::OpenFailed(url));
    }
    tauri_plugin_opener::open_url(&url, None::<&str>)
        .map_err(|error| AppError::OpenFailed(error.to_string()))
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

/// Chooses the certificate for HTTPS: the user's own PEM files, or without
/// `certificate` the one the app issues for itself. Remembers what applies.
#[tauri::command]
pub async fn set_remote_certificate(
    app: AppHandle,
    remote: State<'_, Arc<Remote>>,
    certificate: Option<String>,
    key: Option<String>,
) -> Result<RemoteInfo> {
    let given = |text: Option<String>| text.filter(|text| !text.trim().is_empty());
    let source = match given(certificate) {
        Some(certificate) => tls::Source::Files {
            certificate: certificate.trim().into(),
            key: given(key).map(|key| key.trim().into()),
        },
        None => tls::Source::Generated,
    };
    let info = remote.set_certificate(source);
    remember(&app, |settings| {
        settings.remote_certificate_file = info.certificate_file.clone();
        settings.remote_key_file = info.key_file.clone();
    })?;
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
