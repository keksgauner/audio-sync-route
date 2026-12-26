//! The programs the app relies on: whether mpv and yt-dlp are there, and
//! fetching yt-dlp for the user.
//!
//! Neither comes with the app. mpv plays everything: it is a package of the
//! system, or the app fetches it. yt-dlp is optional: mpv uses
//! it for pages of video sites. Sites change often, so the app can fetch the
//! current one into its data folder. For each program the user chooses which
//! one runs: the fetched one, a file of their own or the one on the computer.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{AppError, Result};
use crate::mpv::process::{locate_binary, locate_ytdl};

/// Where yt-dlp publishes its newest release.
const RELEASE: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download";
/// The file of that release that lists the checksums of all others.
const SUMS: &str = "SHA2-256SUMS";
/// The project at GitHub that builds mpv for this system: a plain program for
/// Windows, an AppImage that brings all it needs for Linux.
const MPV_PROJECT: &str = if cfg!(windows) {
    "shinchiro/mpv-winbuild-cmake"
} else {
    "pkgforge-dev/mpv-AppImage"
};
/// A download far larger than today's is not what was asked for.
const MAX_BYTES: u64 = 200 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(20);

/// Where a program comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    /// Fetched by the app into its data folder.
    App,
    /// A file the user chose, run where it lies.
    Own,
    /// Next to the app or on the PATH.
    Pc,
}

/// What the user chose for a program.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Choice {
    /// `None` until something is chosen: then whatever is there runs.
    pub origin: Option<Origin>,
    /// The user's own file; stays known while another one runs.
    pub file: Option<PathBuf>,
}

/// The choices for both programs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Programs {
    pub mpv: Choice,
    pub ytdlp: Choice,
}

impl Choice {
    /// The origin that applies. `fetched` is the place of the app's own one,
    /// `None` if there is none to fetch here; `on_pc` whether the computer has one.
    fn applying(&self, fetched: Option<&Path>, on_pc: bool) -> Origin {
        match self.origin {
            Some(Origin::Own) if self.file.is_some() => Origin::Own,
            Some(Origin::App) if fetched.is_some() => Origin::App,
            Some(Origin::Pc) => Origin::Pc,
            _ if fetched.is_some_and(Path::is_file) => Origin::App,
            _ if on_pc || fetched.is_none() => Origin::Pc,
            // Nothing there at all: the app can fetch it.
            _ => Origin::App,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tool {
    /// `None` if the program was not found or does not start.
    pub version: Option<String>,
    pub origin: Origin,
    /// The user's own file, if one was chosen.
    pub file: Option<PathBuf>,
    /// The app can fetch one for this kind of computer.
    pub fetchable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tools {
    pub mpv: Tool,
    pub ytdlp: Tool,
}

/// The name of yt-dlp's ready-made program for this system, if there is one.
fn release_file() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Some("yt-dlp_linux"),
        ("linux", "aarch64") => Some("yt-dlp_linux_aarch64"),
        ("windows", "x86_64") => Some("yt-dlp.exe"),
        ("windows", "aarch64") => Some("yt-dlp_arm64.exe"),
        _ => None,
    }
}

/// Where the app keeps the mpv it fetched, inside its data folder `dir`.
pub fn fetched_mpv(dir: &Path) -> PathBuf {
    dir.join(if cfg!(windows) { "mpv.exe" } else { "mpv" })
}

/// Where the fetched mpv keeps what it caches, next to it.
fn mpv_cache(dir: &Path) -> PathBuf {
    dir.join("mpv-cache")
}

/// Keeps an mpv that is an AppImage from asking the user things: whether it
/// may update itself, and whether it may install yt-dlp. The app sees to both.
pub(crate) fn keep_quiet(command: &mut Command, mpv: &Path) {
    command.env("DISABLE_AUTO_UPDATES", "1");
    if let Some(cache) = mpv.parent().map(mpv_cache)
        && cache.is_dir()
    {
        command.env("XDG_CACHE_HOME", cache);
    }
}

/// The file `name` in the folders of the PATH.
fn on_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(name))
        .find(|path| path.is_file())
}

/// The computer's mpv: next to the app or on the PATH.
fn pc_mpv() -> Option<PathBuf> {
    let found = locate_binary();
    if found.is_absolute() {
        return Some(found);
    }
    on_path(found.to_str()?)
}

/// The computer's yt-dlp: next to its mpv or on the PATH.
fn pc_ytdl() -> Option<PathBuf> {
    pc_mpv().and_then(|mpv| locate_ytdl(&mpv)).or_else(|| {
        on_path(if cfg!(windows) {
            "yt-dlp.exe"
        } else {
            "yt-dlp"
        })
    })
}

/// The mpv to use, and where it comes from. It need not be there.
pub fn mpv_in_use(dir: Option<&Path>, choice: &Choice) -> (PathBuf, Origin) {
    let fetched = dir.map(fetched_mpv).filter(|_| mpv_build().is_some());
    let on_pc = pc_mpv();
    let origin = choice.applying(fetched.as_deref(), on_pc.is_some());
    let path = match origin {
        Origin::App => fetched,
        Origin::Own => choice.file.clone(),
        Origin::Pc => on_pc,
    };
    (path.unwrap_or_else(locate_binary), origin)
}

/// What is known about the newest version of a program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolNews {
    /// The newest one released: a version, or the day of mpv's build for Windows.
    pub latest: String,
    /// It is another than the one in use.
    pub newer: bool,
}

/// `None` where it cannot be told: the program is missing, or it is an mpv
/// for Windows that the app did not fetch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct News {
    pub mpv: Option<ToolNews>,
    pub ytdlp: Option<ToolNews>,
}

/// The numbers in a version such as `0.42.0-dev` or `2026.12.12`.
fn numbers(version: &str) -> Vec<u64> {
    version
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|part| part.parse().ok())
        .collect()
}

/// Whether `latest` is a later version than `installed`, by their first
/// `count` numbers: what follows names a build, not a version.
fn is_newer(installed: &str, latest: &str, count: usize) -> bool {
    let first = |version: &str| {
        let mut numbers = numbers(version);
        numbers.resize(count, 0);
        numbers
    };
    first(latest) > first(installed)
}

/// The tag in the address a project's "latest release" leads to.
fn tag_in(address: &str) -> Option<String> {
    let (_, tag) = address.rsplit_once("/releases/tag/")?;
    let tag = tag.trim_start_matches('v');
    (!tag.is_empty() && !tag.contains('/')).then(|| tag.replace("%40", "@"))
}

/// The newest release of a project at GitHub. Asks for the page, which leads
/// on to the release: that way it does not count against the API's limit.
fn latest_tag(project: &str) -> Result<String> {
    let answer = get(&format!("https://github.com/{project}/releases/latest"))?;
    tag_in(answer.get_url()).ok_or(AppError::BadDownload)
}

/// A build's tag as it is shown: `0.42.0@2026-12-11_1797008334` names the
/// version and its day, the rest only tells builds of one day apart.
fn shown_build(tag: &str) -> String {
    let tag = tag.split('_').next().unwrap_or(tag);
    tag.replace('@', ", ")
}

/// Where the app notes which build of mpv it fetched: mpv itself only names
/// the commit it was built from.
fn mpv_note(dir: &Path) -> PathBuf {
    dir.join("mpv.release")
}

/// Asks whether newer versions of the programs are out. Nothing is fetched.
pub fn check(dir: Option<&Path>, tools: &Tools) -> Result<News> {
    let ytdlp = match &tools.ytdlp.version {
        Some(installed) => {
            let latest = latest_tag("yt-dlp/yt-dlp")?;
            Some(ToolNews {
                newer: is_newer(installed, &latest, 3),
                latest,
            })
        }
        None => None,
    };
    let mpv = match &tools.mpv.version {
        None => None,
        // Builds are told apart by their tag: one version is built many times.
        Some(_) if tools.mpv.origin == Origin::App => {
            let latest = latest_tag(MPV_PROJECT)?;
            let fetched = dir.and_then(|dir| fs::read_to_string(mpv_note(dir)).ok());
            Some(ToolNews {
                newer: fetched.map(|tag| tag.trim().trim_start_matches('v').to_string())
                    != Some(latest.clone()),
                latest: shown_build(&latest),
            })
        }
        Some(_) if cfg!(windows) => None,
        Some(installed) => {
            let latest = latest_tag("mpv-player/mpv")?;
            Some(ToolNews {
                newer: is_newer(installed, &latest, 3),
                latest,
            })
        }
    };
    Ok(News { mpv, ytdlp })
}

/// The part of the computer's kind in the names of mpv's builds.
fn mpv_build() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows" | "linux", "x86_64") => Some("x86_64"),
        ("windows" | "linux", "aarch64") => Some("aarch64"),
        _ => None,
    }
}

/// A file of a release: where to get it and its SHA-256.
#[derive(Debug, PartialEq, Eq)]
struct Asset {
    url: String,
    sum: String,
}

/// Picks the plain build of mpv for `build` (`x86_64` or `aarch64`) from
/// what GitHub tells about a release. For Windows that is
/// `mpv-x86_64-20261210-git-….7z`, not the ones for developers or for newer
/// processors only; for Linux `mpv-v0.42.0-anylinux-x86_64.AppImage`.
fn mpv_asset(release: &str, build: &str, windows: bool) -> Option<Asset> {
    let release: serde_json::Value = serde_json::from_str(release).ok()?;
    let start = format!("mpv-{build}-");
    let appimage = format!("-anylinux-{build}.AppImage");
    release.get("assets")?.as_array()?.iter().find_map(|asset| {
        let name = asset.get("name")?.as_str()?;
        let wanted = if windows {
            name.ends_with(".7z")
                && name
                    .strip_prefix(&start)
                    .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
        } else {
            name.starts_with("mpv-v") && name.ends_with(&appimage)
        };
        if !wanted {
            return None;
        }
        let url = asset.get("browser_download_url")?.as_str()?;
        let sum = asset.get("digest")?.as_str()?.strip_prefix("sha256:")?;
        (url.starts_with("https://github.com/") && sum.len() == 64).then(|| Asset {
            url: url.to_string(),
            sum: sum.to_ascii_lowercase(),
        })
    })
}

/// Where the app keeps the yt-dlp it fetched, inside its data folder `dir`.
pub fn fetched_ytdl(dir: &Path) -> PathBuf {
    dir.join(if cfg!(windows) {
        "yt-dlp.exe"
    } else {
        "yt-dlp"
    })
}

/// The yt-dlp to use, and where it comes from. It need not be there; `None`
/// if the computer has none.
pub fn ytdl_in_use(dir: Option<&Path>, choice: &Choice) -> (Option<PathBuf>, Origin) {
    let fetched = dir.map(fetched_ytdl).filter(|_| release_file().is_some());
    let on_pc = pc_ytdl();
    let origin = choice.applying(fetched.as_deref(), on_pc.is_some());
    let path = match origin {
        Origin::App => fetched,
        Origin::Own => choice.file.clone(),
        Origin::Pc => on_pc,
    };
    (path, origin)
}

/// The version in what a program prints for `--version`: mpv says
/// `mpv v0.42.0 Copyright …`, yt-dlp just `2026.12.12`.
fn version_in(output: &str) -> Option<String> {
    let line = output.lines().find(|line| !line.trim().is_empty())?;
    let mut words = line.split_whitespace();
    let first = words.next()?;
    let word = if first == "mpv" { words.next()? } else { first };
    let version = word.trim_start_matches('v');
    version
        .starts_with(|c: char| c.is_ascii_digit())
        .then(|| version.to_string())
}

pub(crate) fn version_of(program: &Path) -> Option<String> {
    let mut command = Command::new(program);
    command
        .arg("--version")
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    keep_quiet(&mut command, program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window flashing up.
        command.creation_flags(0x0800_0000);
    }
    let output = command.output().ok()?;
    version_in(&String::from_utf8_lossy(&output.stdout))
}

/// Looks which programs are there. Starts them, which takes a moment.
pub fn look(dir: Option<&Path>, programs: &Programs) -> Tools {
    let (mpv, mpv_origin) = mpv_in_use(dir, &programs.mpv);
    let (ytdl, ytdl_origin) = ytdl_in_use(dir, &programs.ytdlp);
    Tools {
        mpv: Tool {
            version: version_of(&mpv),
            origin: mpv_origin,
            file: programs.mpv.file.clone(),
            fetchable: mpv_build().is_some(),
        },
        ytdlp: Tool {
            version: ytdl.as_deref().and_then(version_of),
            origin: ytdl_origin,
            file: programs.ytdlp.file.clone(),
            fetchable: release_file().is_some(),
        },
    }
}

/// The checksum the list `sums` gives for the file `name`, in lower case.
fn listed_sum(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (sum, file) = line.split_once(char::is_whitespace)?;
        let is_sum = sum.len() == 64 && sum.chars().all(|c| c.is_ascii_hexdigit());
        (is_sum && file.trim().trim_start_matches('*') == name).then(|| sum.to_ascii_lowercase())
    })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn failed(error: impl std::fmt::Display) -> AppError {
    AppError::Download(error.to_string())
}

fn get(url: &str) -> Result<ureq::Response> {
    ureq::AgentBuilder::new()
        .timeout_connect(TIMEOUT)
        .timeout_read(TIMEOUT)
        .build()
        .get(url)
        // GitHub answers nobody who does not say who is asking.
        .set("User-Agent", "video-audio-sync-route")
        .call()
        .map_err(failed)
}

/// Fetches the newest yt-dlp into the data folder `dir` and gives its place.
/// The download is checked against the checksum published with it, which
/// catches a broken download; the file is only put in place when it matches.
pub fn fetch_ytdl(dir: &Path) -> Result<PathBuf> {
    let name = release_file().ok_or(AppError::NoDownload)?;
    let sums = get(&format!("{RELEASE}/{SUMS}"))?
        .into_string()
        .map_err(failed)?;
    let wanted = listed_sum(&sums, name).ok_or(AppError::BadDownload)?;

    fs::create_dir_all(dir).map_err(failed)?;
    let target = fetched_ytdl(dir);
    let partial = target.with_extension("part");
    download(&format!("{RELEASE}/{name}"), &wanted, &partial)?;
    make_runnable(&partial)?;
    put_in_place(&partial, &target)?;
    Ok(target)
}

/// Marks `file` as a program, which only Unix asks for.
fn make_runnable(file: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(file, fs::Permissions::from_mode(0o755)).map_err(failed)?;
    }
    #[cfg(not(unix))]
    let _ = file;
    Ok(())
}

/// Renames a file. On Windows a virus scanner often holds a file that was
/// just written, for a moment: then it is tried again.
fn rename_patiently(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut tries = if cfg!(windows) { 20 } else { 1 };
    loop {
        tries -= 1;
        match fs::rename(from, to) {
            Err(error) if tries > 0 && error.kind() != std::io::ErrorKind::NotFound => {
                std::thread::sleep(Duration::from_millis(250));
            }
            outcome => return outcome,
        }
    }
}

/// Moves the finished download `partial` to `target`. Only a whole file ever
/// lies there: mpv may be starting the old one right now.
fn put_in_place(partial: &Path, target: &Path) -> Result<()> {
    // Windows does not let a running program be replaced, but lets it be renamed.
    let old = target.with_extension("old");
    let _ = fs::remove_file(&old);
    if cfg!(windows) && target.exists() {
        rename_patiently(target, &old).map_err(failed)?;
    }
    if let Err(error) = rename_patiently(partial, target) {
        // Better the old program than none.
        if !target.exists() {
            let _ = fs::rename(&old, target);
        }
        return Err(failed(error));
    }
    let _ = fs::remove_file(&old);
    Ok(())
}

/// Downloads `url` into the file `to` and checks it against the SHA-256
/// `wanted`. A file that does not match is removed again.
fn download(url: &str, wanted: &str, to: &Path) -> Result<()> {
    let mut reader = get(url)?.into_reader().take(MAX_BYTES);
    let mut file = fs::File::create(to).map_err(failed)?;
    let mut digest = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    loop {
        let count = reader.read(&mut buffer).map_err(failed)?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
        file.write_all(&buffer[..count]).map_err(failed)?;
    }
    drop(file);
    if hex(&digest.finalize()) != wanted {
        let _ = fs::remove_file(to);
        return Err(AppError::BadDownload);
    }
    Ok(())
}

/// Takes `mpv.exe` out of the 7z archive at `archive` and writes it to `to`.
fn unpack_mpv(archive: &Path, to: &Path) -> Result<()> {
    let mut reader = sevenz_rust2::ArchiveReader::open(archive, sevenz_rust2::Password::empty())
        .map_err(failed)?;
    let program = reader.read_file("mpv.exe").map_err(failed)?;
    fs::write(to, program).map_err(failed)
}

/// Fetches the newest mpv into the data folder `dir` and gives its place. Checked against the checksum GitHub lists for the download.
pub fn fetch_mpv(dir: &Path) -> Result<PathBuf> {
    let build = mpv_build().ok_or(AppError::NoDownload)?;
    let about = format!("https://api.github.com/repos/{MPV_PROJECT}/releases/latest");
    let release = get(&about)?.into_string().map_err(failed)?;
    let asset = mpv_asset(&release, build, cfg!(windows)).ok_or(AppError::BadDownload)?;

    fs::create_dir_all(dir).map_err(failed)?;
    let target = fetched_mpv(dir);
    let partial = target.with_extension("part");
    if cfg!(windows) {
        let archive = dir.join("mpv.7z.part");
        download(&asset.url, &asset.sum, &archive)?;
        let unpacked = unpack_mpv(&archive, &partial);
        let _ = fs::remove_file(&archive);
        unpacked?;
    } else {
        download(&asset.url, &asset.sum, &partial)?;
        make_runnable(&partial)?;
        // With this file there it does not offer to install yt-dlp.
        fs::create_dir_all(mpv_cache(dir)).map_err(failed)?;
        fs::write(mpv_cache(dir).join(".no-ytdlp-mpv"), "").map_err(failed)?;
    }
    put_in_place(&partial, &target)?;
    // Without it the next look takes this build for an old one, no more.
    let tag = serde_json::from_str::<serde_json::Value>(&release)
        .ok()
        .and_then(|release| Some(release.get("tag_name")?.as_str()?.to_string()));
    let _ = fs::write(mpv_note(dir), tag.unwrap_or_default());
    Ok(target)
}

/// Takes `file` as the user's own program if it tells its version.
pub fn own(file: &Path) -> Result<Choice> {
    if version_of(file).is_none() {
        return Err(AppError::NotTheProgram);
    }
    Ok(Choice {
        origin: Some(Origin::Own),
        file: Some(file.to_path_buf()),
    })
}

/// Removes the mpv the app fetched; one installed elsewhere, if any, is used
/// again. Windows does not let go of a program that runs.
pub fn remove_mpv(dir: &Path) -> Result<()> {
    match fs::remove_file(fetched_mpv(dir)) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err(AppError::ProgramInUse),
        Ok(()) => {}
    }
    let _ = fs::remove_file(mpv_note(dir));
    let _ = fs::remove_dir_all(mpv_cache(dir));
    Ok(())
}

/// Removes the yt-dlp the app fetched; another one, if any, is used again.
pub fn remove_ytdl(dir: &Path) -> Result<()> {
    match fs::remove_file(fetched_ytdl(dir)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(failed(error)),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_read_from_what_the_programs_print() {
        assert_eq!(
            version_in("mpv v0.42.0 Copyright © 2000-2026 mpv/MPlayer/mplayer2 projects\n"),
            Some("0.42.0".to_string())
        );
        assert_eq!(
            version_in("mpv 0.34.1 Copyright"),
            Some("0.34.1".to_string())
        );
        assert_eq!(version_in("\n2026.12.12\n"), Some("2026.12.12".to_string()));
        assert_eq!(version_in(""), None);
        assert_eq!(version_in("command not found"), None);
        assert_eq!(version_in("mpv"), None);
    }

    #[test]
    fn a_later_version_is_told_from_the_same_or_an_older_one() {
        assert!(is_newer("2026.12.01", "2026.12.12", 3));
        assert!(is_newer("0.39.0", "0.42.0", 3));
        assert!(is_newer("0.9.0", "0.10.0", 3));
        assert!(!is_newer("2026.12.12", "2026.12.12", 3));
        // A nightly or a build from git counts as its version.
        assert!(!is_newer("2026.12.12.232000", "2026.12.12", 3));
        assert!(!is_newer("0.42.0-123-gafd3864", "0.42.0", 3));
        assert!(!is_newer("0.43.0-dev", "0.42.0", 3));
        assert!(!is_newer("0.42.0", "nightly", 3));
    }

    #[test]
    fn the_newest_release_is_read_from_where_its_page_leads() {
        let page = "https://github.com/yt-dlp/yt-dlp/releases/tag/2026.12.12";
        assert_eq!(tag_in(page), Some("2026.12.12".to_string()));
        let page = "https://github.com/mpv-player/mpv/releases/tag/v0.42.0";
        assert_eq!(tag_in(page), Some("0.42.0".to_string()));
        let page = "https://github.com/x/y/releases/tag/v0.42.0%402026-12-11_1797008334";
        let tag = tag_in(page).unwrap();
        assert_eq!(tag, "0.42.0@2026-12-11_1797008334");
        assert_eq!(shown_build(&tag), "0.42.0, 2026-12-11");
        assert_eq!(shown_build("20261210"), "20261210");
        // No release at all leads to the list.
        assert_eq!(tag_in("https://github.com/x/y/releases"), None);
        assert_eq!(tag_in("https://github.com/x/y/releases/tag/"), None);
    }

    #[test]
    fn the_fetched_mpv_goes_with_the_note_of_its_build() {
        let dir =
            std::env::temp_dir().join(format!("audio-sync-route-tools-mpv-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(fetched_mpv(&dir), "x").unwrap();
        fs::write(mpv_note(&dir), "20261210").unwrap();
        fs::create_dir_all(mpv_cache(&dir)).unwrap();
        // An AppImage there is told not to ask the user anything.
        let mut command = Command::new(fetched_mpv(&dir));
        keep_quiet(&mut command, &fetched_mpv(&dir));
        let set: Vec<_> = command
            .get_envs()
            .filter_map(|(name, _)| name.to_str())
            .collect();
        assert_eq!(set, ["DISABLE_AUTO_UPDATES", "XDG_CACHE_HOME"]);
        remove_mpv(&dir).unwrap();
        assert!(!fetched_mpv(&dir).exists() && !mpv_note(&dir).exists());
        assert!(!mpv_cache(&dir).exists());
        // Nothing there is no failure.
        remove_mpv(&dir).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn an_own_program_must_tell_its_version() {
        use std::os::unix::fs::PermissionsExt;
        let dir =
            std::env::temp_dir().join(format!("audio-sync-route-tools-own-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let script = |name: &str, body: &str| {
            let path = dir.join(name);
            fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            path
        };
        let good = script("good", "echo 2026.01.02");
        let choice = own(&good).unwrap();
        assert_eq!(
            ytdl_in_use(Some(&dir), &choice),
            (Some(good.clone()), Origin::Own)
        );
        assert_eq!(mpv_in_use(Some(&dir), &choice), (good, Origin::Own));
        let bad = script("bad", "echo hello");
        assert!(matches!(own(&bad), Err(AppError::NotTheProgram)));
        let text = dir.join("text.txt");
        fs::write(&text, "x").unwrap();
        assert!(matches!(own(&text), Err(AppError::NotTheProgram)));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_program_stays_if_the_new_one_cannot_take_its_place() {
        let dir =
            std::env::temp_dir().join(format!("audio-sync-route-tools-put-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let target = dir.join("program");
        fs::write(&target, "old").unwrap();
        assert!(put_in_place(&dir.join("missing.part"), &target).is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "old");
        fs::write(dir.join("new.part"), "new").unwrap();
        put_in_place(&dir.join("new.part"), &target).unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "new");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn nothing_is_asked_about_a_program_that_is_missing() {
        let missing = |fetchable| Tool {
            version: None,
            origin: Origin::Pc,
            file: None,
            fetchable,
        };
        let none = Tools {
            mpv: missing(false),
            ytdlp: missing(true),
        };
        let news = check(None, &none).unwrap();
        assert_eq!((news.mpv, news.ytdlp), (None, None));
    }

    #[test]
    fn the_checksum_of_a_file_is_found_in_the_list() {
        let a = "a".repeat(64);
        let b = "B".repeat(64);
        let sums = format!("{a}  yt-dlp\n{b} *yt-dlp.exe\nshort  yt-dlp_linux\n");
        assert_eq!(listed_sum(&sums, "yt-dlp"), Some(a));
        assert_eq!(listed_sum(&sums, "yt-dlp.exe"), Some("b".repeat(64)));
        assert_eq!(listed_sum(&sums, "yt-dlp_linux"), None);
        assert_eq!(listed_sum(&sums, "yt-dlp_macos"), None);
    }

    #[test]
    fn the_chosen_origin_applies_and_else_what_is_there() {
        let dir =
            std::env::temp_dir().join(format!("audio-sync-route-tools-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let fetched = fetched_ytdl(&dir);
        let place = Some(fetched.as_path());
        let choice = |origin, file: Option<&str>| Choice {
            origin,
            file: file.map(PathBuf::from),
        };
        let any = Choice::default();
        // Nothing fetched yet: the computer's, else the one to be fetched.
        assert_eq!(any.applying(place, true), Origin::Pc);
        assert_eq!(any.applying(place, false), Origin::App);
        assert_eq!(any.applying(None, false), Origin::Pc);
        fs::write(&fetched, "").unwrap();
        assert_eq!(any.applying(place, true), Origin::App);
        // A choice holds, whatever else is there.
        let pc = choice(Some(Origin::Pc), Some("/own"));
        assert_eq!(pc.applying(place, false), Origin::Pc);
        let own = choice(Some(Origin::Own), Some("/own"));
        assert_eq!(own.applying(place, true), Origin::Own);
        // One that cannot apply here does not.
        assert_eq!(
            choice(Some(Origin::Own), None).applying(None, true),
            Origin::Pc
        );
        assert_eq!(
            choice(Some(Origin::App), None).applying(None, true),
            Origin::Pc
        );
        remove_ytdl(&dir).unwrap();
        remove_ytdl(&dir).unwrap();
        assert!(!fetched.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_plain_build_of_mpv_is_picked_from_a_release() {
        let sum = "c".repeat(64);
        let asset = |name: &str| {
            format!(
                r#"{{"name":"{name}","browser_download_url":"https://github.com/x/y/releases/download/1/{name}","digest":"sha256:{sum}"}}"#
            )
        };
        let release = format!(
            r#"{{"assets":[{},{},{},{},{}]}}"#,
            asset("ffmpeg-x86_64-git-a0.7z"),
            asset("mpv-dev-x86_64-20261210-git-af.7z"),
            asset("mpv-x86_64-v3-20261210-git-af.7z"),
            asset("mpv-x86_64-20261210-git-af.7z"),
            asset("mpv-aarch64-20261210-git-af.7z"),
        );
        let picked = mpv_asset(&release, "x86_64", true).unwrap();
        assert!(picked.url.ends_with("/mpv-x86_64-20261210-git-af.7z"));
        assert_eq!(picked.sum, sum);
        assert!(
            mpv_asset(&release, "aarch64", true)
                .unwrap()
                .url
                .ends_with("/mpv-aarch64-20261210-git-af.7z")
        );
        assert_eq!(mpv_asset(&release, "i686", true), None);
        assert_eq!(mpv_asset("{}", "x86_64", true), None);
        assert_eq!(mpv_asset(&release, "x86_64", false), None);
        let release = format!(
            r#"{{"assets":[{},{},{}]}}"#,
            asset("mpv-v0.42.0-anylinux-aarch64.AppImage"),
            asset("mpv-v0.42.0-anylinux-x86_64.AppImage.zsync"),
            asset("mpv-v0.42.0-anylinux-x86_64.AppImage"),
        );
        let picked = mpv_asset(&release, "x86_64", false).unwrap();
        assert!(picked.url.ends_with("-x86_64.AppImage"));
    }

    /// Needs the network and fetches some 35 MB: run by hand.
    #[test]
    #[ignore = "downloads mpv for Windows"]
    fn mpv_for_windows_is_fetched_and_unpacked() {
        let dir = std::env::temp_dir().join(format!("audio-sync-route-mpv-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let about = "https://api.github.com/repos/shinchiro/mpv-winbuild-cmake/releases/latest";
        let release = get(about).unwrap().into_string().unwrap();
        let asset = mpv_asset(&release, "x86_64", true).unwrap();
        let archive = dir.join("mpv.7z");
        download(&asset.url, &asset.sum, &archive).unwrap();
        let program = dir.join("mpv.exe");
        unpack_mpv(&archive, &program).unwrap();
        let bytes = fs::read(&program).unwrap();
        // Every Windows program starts with these two letters.
        assert_eq!(&bytes[..2], b"MZ");
        assert!(bytes.len() > 10 * 1024 * 1024);
        fs::remove_dir_all(dir).unwrap();
    }

    /// Needs the network and fetches some 31 MB: run by hand.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "downloads mpv for Linux and starts it"]
    fn mpv_for_linux_is_fetched_and_starts() {
        let dir =
            std::env::temp_dir().join(format!("audio-sync-route-mpv-linux-{}", std::process::id()));
        let fetched = fetch_mpv(&dir).unwrap();
        assert!(version_of(&fetched).is_some());
        remove_mpv(&dir).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    /// Needs the network and fetches some 35 MB: run by hand.
    #[test]
    #[ignore = "downloads yt-dlp"]
    fn yt_dlp_is_fetched_and_starts() {
        let dir =
            std::env::temp_dir().join(format!("audio-sync-route-ytdl-{}", std::process::id()));
        let fetched = fetch_ytdl(&dir).unwrap();
        assert_eq!(fetched, fetched_ytdl(&dir));
        assert!(version_of(&fetched).is_some());
        // A second time replaces the first.
        fetch_ytdl(&dir).unwrap();
        assert!(!fetched.with_extension("part").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn bytes_are_written_as_hex() {
        assert_eq!(hex(&[0, 15, 255]), "000fff");
    }
}
