//! The programs the app relies on: whether mpv and yt-dlp are there, and
//! fetching yt-dlp for the user.
//!
//! Neither comes with the app. mpv plays everything: on Linux it is a package
//! of the system, on Windows the app fetches it. yt-dlp is optional: mpv uses
//! it for pages of video sites. Sites change often, so the app can fetch the
//! current one. What the app fetched lies in its data folder and wins over
//! any other.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::error::{AppError, Result};
use crate::mpv::process::{locate_binary, locate_ytdl};

/// Where yt-dlp publishes its newest release.
const RELEASE: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download";
/// The file of that release that lists the checksums of all others.
const SUMS: &str = "SHA2-256SUMS";
/// Where the builds of mpv for Windows are published, as GitHub tells it.
const MPV_RELEASE: &str =
    "https://api.github.com/repos/shinchiro/mpv-winbuild-cmake/releases/latest";
/// A download far larger than today's is not what was asked for.
const MAX_BYTES: u64 = 200 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tool {
    /// `None` if the program was not found or does not start.
    pub version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tools {
    pub mpv: Tool,
    pub ytdlp: Tool,
    /// The yt-dlp in use is the one the app fetched.
    pub ytdlp_fetched: bool,
    /// There is a yt-dlp to fetch for this kind of computer.
    pub ytdlp_fetchable: bool,
    /// The mpv in use is the one the app fetched.
    pub mpv_fetched: bool,
    /// The app can fetch mpv here: on Windows. Elsewhere it is a package of the system.
    pub mpv_fetchable: bool,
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
    dir.join("mpv.exe")
}

/// The mpv to use: the fetched one, else one next to the app or on the PATH.
pub fn mpv_in_use(dir: Option<&Path>) -> PathBuf {
    dir.map(fetched_mpv)
        .filter(|path| cfg!(windows) && path.is_file())
        .unwrap_or_else(locate_binary)
}

/// The part of the computer's kind in the names of mpv's builds for Windows.
fn mpv_build() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Some("x86_64"),
        ("windows", "aarch64") => Some("aarch64"),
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
/// what GitHub tells about a release: `mpv-x86_64-20261210-git-….7z`, not
/// the ones for developers or for newer processors only.
fn mpv_asset(release: &str, build: &str) -> Option<Asset> {
    let release: serde_json::Value = serde_json::from_str(release).ok()?;
    let start = format!("mpv-{build}-");
    release.get("assets")?.as_array()?.iter().find_map(|asset| {
        let name = asset.get("name")?.as_str()?;
        let dated = name
            .strip_prefix(&start)
            .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
        if !dated || !name.ends_with(".7z") {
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

/// The yt-dlp mpv is to use: the fetched one, else one that came with mpv.
/// `None` leaves mpv to look on the PATH.
pub fn ytdl_in_use(dir: Option<&Path>, mpv: &Path) -> Option<PathBuf> {
    dir.map(fetched_ytdl)
        .filter(|path| path.is_file())
        .or_else(|| locate_ytdl(mpv))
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

fn version_of(program: &Path) -> Option<String> {
    let mut command = Command::new(program);
    command
        .arg("--version")
        .stdin(Stdio::null())
        .stderr(Stdio::null());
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
pub fn look(dir: Option<&Path>) -> Tools {
    let mpv = mpv_in_use(dir);
    let mpv_fetched = dir.is_some_and(|dir| mpv == fetched_mpv(dir));
    let ytdl = ytdl_in_use(dir, &mpv);
    let ytdlp_fetched = dir.is_some_and(|dir| ytdl.as_deref() == Some(&fetched_ytdl(dir)));
    let ytdl = ytdl.unwrap_or_else(|| PathBuf::from("yt-dlp"));
    Tools {
        mpv: Tool {
            version: version_of(&mpv),
        },
        ytdlp: Tool {
            version: version_of(&ytdl),
        },
        ytdlp_fetched,
        ytdlp_fetchable: release_file().is_some(),
        mpv_fetched,
        mpv_fetchable: mpv_build().is_some(),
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
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&partial, fs::Permissions::from_mode(0o755)).map_err(failed)?;
    }
    put_in_place(&partial, &target)?;
    Ok(target)
}

/// Moves the finished download `partial` to `target`. Only a whole file ever
/// lies there: mpv may be starting the old one right now.
fn put_in_place(partial: &Path, target: &Path) -> Result<()> {
    // Windows does not let a running program be replaced, but lets it be renamed.
    let old = target.with_extension("old");
    let _ = fs::remove_file(&old);
    if cfg!(windows) && target.exists() {
        fs::rename(target, &old).map_err(failed)?;
    }
    fs::rename(partial, target).map_err(failed)?;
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

/// Fetches the newest mpv for Windows into the data folder `dir` and gives
/// its place. Checked against the checksum GitHub lists for the download.
pub fn fetch_mpv(dir: &Path) -> Result<PathBuf> {
    let build = mpv_build().ok_or(AppError::NoDownload)?;
    let release = get(MPV_RELEASE)?.into_string().map_err(failed)?;
    let asset = mpv_asset(&release, build).ok_or(AppError::BadDownload)?;

    fs::create_dir_all(dir).map_err(failed)?;
    let target = fetched_mpv(dir);
    let archive = dir.join("mpv.7z.part");
    let partial = target.with_extension("part");
    download(&asset.url, &asset.sum, &archive)?;
    let unpacked = unpack_mpv(&archive, &partial);
    let _ = fs::remove_file(&archive);
    unpacked?;
    put_in_place(&partial, &target)?;
    Ok(target)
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
    fn the_fetched_yt_dlp_wins_over_one_that_came_with_mpv() {
        let dir =
            std::env::temp_dir().join(format!("audio-sync-route-tools-{}", std::process::id()));
        fs::create_dir_all(dir.join("mpv")).unwrap();
        let mpv = dir.join("mpv").join("mpv");
        assert_eq!(ytdl_in_use(Some(&dir), &mpv), None);
        assert_eq!(ytdl_in_use(None, &mpv), None);
        let bundled = dir.join("mpv").join(if cfg!(windows) {
            "yt-dlp.exe"
        } else {
            "yt-dlp"
        });
        fs::write(&bundled, "").unwrap();
        assert_eq!(ytdl_in_use(Some(&dir), &mpv), Some(bundled.clone()));
        fs::write(fetched_ytdl(&dir), "").unwrap();
        assert_eq!(ytdl_in_use(Some(&dir), &mpv), Some(fetched_ytdl(&dir)));
        assert_eq!(ytdl_in_use(None, &mpv), Some(bundled));
        remove_ytdl(&dir).unwrap();
        remove_ytdl(&dir).unwrap();
        assert!(!fetched_ytdl(&dir).exists());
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
        let picked = mpv_asset(&release, "x86_64").unwrap();
        assert!(picked.url.ends_with("/mpv-x86_64-20261210-git-af.7z"));
        assert_eq!(picked.sum, sum);
        assert!(
            mpv_asset(&release, "aarch64")
                .unwrap()
                .url
                .ends_with("/mpv-aarch64-20261210-git-af.7z")
        );
        assert_eq!(mpv_asset(&release, "i686"), None);
        assert_eq!(mpv_asset("{}", "x86_64"), None);
    }

    /// Needs the network and fetches some 35 MB: run by hand.
    #[test]
    #[ignore = "downloads mpv for Windows"]
    fn mpv_for_windows_is_fetched_and_unpacked() {
        let dir = std::env::temp_dir().join(format!("audio-sync-route-mpv-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let release = get(MPV_RELEASE).unwrap().into_string().unwrap();
        let asset = mpv_asset(&release, "x86_64").unwrap();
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
