//! Settings that outlive the session, kept as JSON in the app's config folder.

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::lang::Lang;

const FILE_NAME: &str = "settings.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// Whether the remote control is reachable from the local network.
    pub remote_enabled: bool,
    /// The address the remote control listens on; `0.0.0.0` stands for all.
    pub remote_address: String,
    pub remote_port: u16,
    /// Whether the remote control is encrypted, with a certificate of the app's own.
    pub remote_https: bool,
    /// The user's own certificate for HTTPS, a PEM file; without one the app issues its own.
    pub remote_certificate_file: Option<String>,
    /// The key to it, if it is not in the certificate's file.
    pub remote_key_file: Option<String>,
    /// Whether the remote control asks for the name and password below.
    pub remote_login: bool,
    pub remote_user: String,
    /// Never the password itself.
    pub remote_password_hash: String,
    /// Whether a film's picture is shown.
    pub show_video: bool,
    /// The most lines the picture of a fetched video has; null for the best there is.
    pub max_height: Option<u32>,
    /// The most kbit/s the sound of a video of a site may have; `None` for the best.
    pub max_sound: Option<u32>,
    /// Whether the clips show the waveform of their audio track.
    pub show_waveform: bool,
    /// The language of the interface: `de` or `en`.
    pub language: Lang,
    /// Whether browsers on the remote control may play the sound themselves.
    pub allow_listening: bool,
    /// Whether browsers on the remote control may show the film's picture.
    pub allow_picture: bool,
    /// Whether browsers on the remote control may steer playback.
    pub allow_control: bool,
    /// Whether browsers on the remote control may send files to this machine.
    pub allow_upload: bool,
    /// The largest file they may send, in GB; 0 for any size.
    pub max_upload: u32,
    /// Whether the app asks at its start if a newer version is out.
    pub check_updates: bool,
    /// Whether it is also offered previews, which are not finished yet.
    pub preview_updates: bool,
    /// Which mpv and which yt-dlp run.
    pub programs: crate::tools::Programs,
    /// The browser yt-dlp takes cookies from; empty for none.
    pub ytdlp_cookies: String,
    /// What runs JavaScript for yt-dlp; empty for whatever is there.
    pub ytdlp_runtime: String,
    /// Whether yt-dlp may fetch its scripts for YouTube from its project.
    pub ytdlp_scripts: bool,
    /// How many fetched videos are kept that nothing uses any more.
    pub kept_videos: usize,
    /// The most Mbit/s downloads and browsers may take; 0 for no limit.
    pub transfer_limit: u32,
    /// Further arguments for every start of yt-dlp.
    pub ytdlp_args: String,
    /// Further arguments for every start of mpv.
    pub mpv_args: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            // There at once for a phone or a second computer, but encrypted.
            remote_enabled: true,
            remote_address: "0.0.0.0".to_string(),
            remote_port: 7420,
            remote_https: true,
            remote_certificate_file: None,
            remote_key_file: None,
            remote_login: false,
            remote_user: String::new(),
            remote_password_hash: String::new(),
            show_video: true,
            max_height: Some(crate::downloads::DEFAULT_MAX_HEIGHT),
            max_sound: None,
            show_waveform: false,
            language: Lang::De,
            allow_listening: true,
            allow_picture: true,
            allow_control: true,
            allow_upload: true,
            max_upload: 10,
            check_updates: true,
            preview_updates: false,
            programs: crate::tools::Programs::default(),
            ytdlp_cookies: String::new(),
            ytdlp_runtime: String::new(),
            // What it fetches is run: only if the user wants that.
            ytdlp_scripts: false,
            kept_videos: crate::downloads::DEFAULT_KEPT,
            transfer_limit: 0,
            ytdlp_args: String::new(),
            mpv_args: String::new(),
        }
    }
}

impl Settings {
    /// Reads the settings from `dir`. A missing or damaged file gives the defaults.
    pub fn load(dir: &Path) -> Self {
        fs::read_to_string(dir.join(FILE_NAME))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Changes the saved settings in `dir` and leaves the others as they are.
    pub fn update(dir: &Path, change: impl FnOnce(&mut Self)) -> io::Result<()> {
        let mut settings = Self::load(dir);
        change(&mut settings);
        settings.save(dir)
    }

    /// Writes to a temporary file first, so a crash never leaves half a file behind.
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let temporary = dir.join(format!("{FILE_NAME}.tmp"));
        fs::write(&temporary, serde_json::to_vec_pretty(self)?)?;
        fs::rename(temporary, dir.join(FILE_NAME))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "audio-sync-route-settings-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn round_trip() {
        let dir = scratch("round-trip");
        let settings = Settings {
            remote_enabled: true,
            show_video: false,
            ..Settings::default()
        };
        settings.save(&dir).unwrap();
        assert_eq!(Settings::load(&dir), settings);
        assert!(!dir.join("settings.json.tmp").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_or_damaged_file_gives_defaults() {
        let dir = scratch("damaged");
        assert_eq!(Settings::load(&dir), Settings::default());
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("settings.json"), b"{ kaputt").unwrap();
        assert_eq!(Settings::load(&dir), Settings::default());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn remote_and_picture_are_on_until_changed() {
        let defaults = Settings::default();
        assert!(defaults.remote_enabled && defaults.remote_https);
        assert!(defaults.allow_control && defaults.allow_upload);
        assert!(defaults.allow_listening && defaults.allow_picture);
        assert!(defaults.show_video);
        assert!(!defaults.show_waveform);
        assert_eq!(defaults.language, Lang::De);
        // What was switched off before stays off.
        let kept: Settings =
            serde_json::from_str(r#"{"remoteEnabled":false,"allowUpload":false}"#).unwrap();
        assert!(!kept.remote_enabled && !kept.allow_upload);
        // A file from before the picture setting existed keeps the picture on.
        let dir = scratch("older");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("settings.json"), br#"{"remoteEnabled":true}"#).unwrap();
        let loaded = Settings::load(&dir);
        assert!(loaded.remote_enabled && loaded.show_video);
        // News of finished versions only, until previews are asked for.
        assert!(loaded.check_updates && !loaded.preview_updates);
        assert_eq!(
            (loaded.remote_address.as_str(), loaded.remote_port),
            ("0.0.0.0", 7420)
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn changing_one_setting_keeps_the_other() {
        let dir = scratch("update");
        Settings::update(&dir, |s| s.remote_enabled = true).unwrap();
        Settings::update(&dir, |s| s.show_video = false).unwrap();
        assert_eq!(
            Settings::load(&dir),
            Settings {
                remote_enabled: true,
                show_video: false,
                ..Settings::default()
            }
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn unknown_fields_are_ignored() {
        let dir = scratch("unknown");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("settings.json"),
            br#"{"remoteEnabled":true,"spaeter":1}"#,
        )
        .unwrap();
        assert!(Settings::load(&dir).remote_enabled);
        fs::remove_dir_all(&dir).unwrap();
    }
}
