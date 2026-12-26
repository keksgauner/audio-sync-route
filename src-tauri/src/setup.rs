//! The outputs as the user set them up, saved to a file the user chooses and
//! loaded from it again: the project file, see `docs/richtlinien/ablage.md`.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, Result};
use crate::mpv::protocol::AUTO_DEVICE;

/// Ending of a project file.
pub const EXTENSION: &str = "srproj";
/// The format written now. A file with a higher number is from a newer app.
pub const VERSION: u32 = 1;

/// One output: everything the user can set on it, and what it plays.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct OutputSetup {
    pub name: Option<String>,
    pub device: String,
    /// 0..=100
    pub volume: f64,
    pub muted: bool,
    /// Heard in linked browsers only; `device` is kept for later.
    pub remote_only: bool,
    pub offset_ms: f64,
    /// A file's path or a stream's address. The file itself is not copied.
    pub source: Option<String>,
    pub track: Option<i64>,
}

impl Default for OutputSetup {
    fn default() -> Self {
        Self {
            name: None,
            device: AUTO_DEVICE.to_string(),
            volume: 100.0,
            muted: false,
            remote_only: false,
            offset_ms: 0.0,
            source: None,
            track: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Setup {
    pub version: u32,
    /// When it was saved, in seconds since 1970.
    pub saved_at: u64,
    /// Place of the main output in `outputs`.
    pub master: usize,
    pub outputs: Vec<OutputSetup>,
    /// Everything in the pool, whether an output plays it or not.
    pub pool: Vec<String>,
    /// By how many dB each of them plays louder, in the same order.
    pub pool_gains: Vec<f64>,
    /// Only in what the app keeps by itself, see `last.rs`: volume of all
    /// outputs, speed and position in seconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speed: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<f64>,
}

/// A stream address; everything else is a file's path.
fn is_stream(source: &str) -> bool {
    source.contains("://")
}

/// How a source is written into the file: relative to the file's folder if it
/// lies below it, so both can be moved together; otherwise as it is.
fn stored_source(source: &str, folder: &Path) -> String {
    if is_stream(source) {
        return source.to_string();
    }
    match Path::new(source).strip_prefix(folder) {
        Ok(relative)
            if relative
                .components()
                .all(|part| matches!(part, Component::Normal(_))) =>
        {
            // Forward slashes are understood on Linux and Windows alike.
            relative
                .components()
                .map(|part| part.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/")
        }
        _ => source.to_string(),
    }
}

/// The reverse of `stored_source`.
fn resolved_source(source: &str, folder: &Path) -> String {
    if is_stream(source) || Path::new(source).is_absolute() {
        source.to_string()
    } else {
        folder.join(source).display().to_string()
    }
}

fn folder_of(path: &Path) -> &Path {
    path.parent()
        .filter(|folder| !folder.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

impl Setup {
    /// Marks the setup as saved now, in the current format.
    pub fn stamped(mut self) -> Self {
        self.version = VERSION;
        self.saved_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        self
    }

    /// Reads a project file. Sources come back as full paths.
    pub fn load(path: &Path) -> Result<Self> {
        let unreadable = || AppError::SetupUnreadable(path.display().to_string());
        let text = fs::read_to_string(path).map_err(|_| unreadable())?;
        let mut setup: Self = serde_json::from_str(&text).map_err(|_| unreadable())?;
        if setup.version > VERSION {
            return Err(AppError::SetupTooNew);
        }
        // Any JSON object would pass for a setup; ours says which format it is.
        if setup.version == 0 {
            return Err(unreadable());
        }
        let folder = folder_of(path);
        for output in &mut setup.outputs {
            output.source = output
                .source
                .take()
                .map(|source| resolved_source(&source, folder));
        }
        for source in &mut setup.pool {
            *source = resolved_source(source, folder);
        }
        Ok(setup)
    }

    /// Writes a project file and gives the path written, which gets the
    /// ending `.srproj` if it has none. Writes to a temporary file first, so a
    /// crash never leaves half a file behind.
    pub fn save(&self, path: &Path) -> io::Result<PathBuf> {
        let path = if path.extension().is_some() {
            path.to_path_buf()
        } else {
            path.with_extension(EXTENSION)
        };
        let folder = folder_of(&path);
        let mut stored = self.clone();
        for output in &mut stored.outputs {
            output.source = output
                .source
                .take()
                .map(|source| stored_source(&source, folder));
        }
        for source in &mut stored.pool {
            *source = stored_source(source, folder);
        }
        let mut temporary = path.clone().into_os_string();
        temporary.push(".tmp");
        fs::write(&temporary, serde_json::to_vec_pretty(&stored)?)?;
        fs::rename(&temporary, &path)?;
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "audio-sync-route-setup-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn output(source: &str) -> OutputSetup {
        OutputSetup {
            source: Some(source.to_string()),
            ..OutputSetup::default()
        }
    }

    #[test]
    fn round_trip() {
        let dir = scratch("round-trip");
        let setup = Setup {
            master: 1,
            outputs: vec![
                OutputSetup {
                    name: Some("Kopfhörer".to_string()),
                    device: "pipewire/headset".to_string(),
                    volume: 60.0,
                    muted: true,
                    remote_only: true,
                    offset_ms: -120.0,
                    source: Some("/filme/film.mkv".to_string()),
                    track: Some(2),
                },
                OutputSetup::default(),
            ],
            ..Setup::default()
        }
        .stamped();
        assert_eq!(setup.version, VERSION);
        assert!(setup.saved_at > 1_700_000_000);
        // Without an ending the file gets ours.
        let written = setup.save(&dir.join("abend")).unwrap();
        assert_eq!(written, dir.join("abend.srproj"));
        assert_eq!(Setup::load(&written).unwrap(), setup);
        assert!(!dir.join("abend.srproj.tmp").exists());
        // An ending the user chose stays.
        assert_eq!(
            setup.save(&dir.join("abend.json")).unwrap(),
            dir.join("abend.json")
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn sources_below_the_file_are_kept_relative_to_it() {
        let dir = scratch("relative");
        let below = dir.join("ton").join("deutsch.flac").display().to_string();
        let setup = Setup {
            outputs: vec![
                output(&below),
                output("/woanders/film.mkv"),
                output("https://example.org/live.m3u8"),
            ],
            pool: vec![below.clone(), "/woanders/film.mkv".to_string()],
            pool_gains: vec![-3.5, 0.0],
            ..Setup::default()
        }
        .stamped();
        let file = setup.save(&dir.join("abend.srproj")).unwrap();
        let written: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(written["outputs"][0]["source"], "ton/deutsch.flac");
        assert_eq!(written["outputs"][1]["source"], "/woanders/film.mkv");
        assert_eq!(
            written["outputs"][2]["source"],
            "https://example.org/live.m3u8"
        );
        assert_eq!(Setup::load(&file).unwrap(), setup);

        // Moved together with its sources, the file finds them at the new place.
        let moved = scratch("relative-moved");
        fs::rename(&file, moved.join("abend.srproj")).unwrap();
        let loaded = Setup::load(&moved.join("abend.srproj")).unwrap();
        assert_eq!(
            loaded.outputs[0].source.as_deref(),
            Some(
                moved
                    .join("ton/deutsch.flac")
                    .display()
                    .to_string()
                    .as_str()
            )
        );
        assert_eq!(
            loaded.outputs[1].source.as_deref(),
            Some("/woanders/film.mkv")
        );
        fs::remove_dir_all(&dir).unwrap();
        fs::remove_dir_all(&moved).unwrap();
    }

    #[test]
    fn other_damaged_and_newer_files_are_refused() {
        let dir = scratch("refused");
        let file = dir.join("abend.srproj");
        assert!(matches!(
            Setup::load(&file),
            Err(AppError::SetupUnreadable(_))
        ));
        fs::write(&file, b"{ kaputt").unwrap();
        assert!(matches!(
            Setup::load(&file),
            Err(AppError::SetupUnreadable(_))
        ));
        // Some other JSON file.
        fs::write(&file, br#"{"name":"etwas anderes"}"#).unwrap();
        assert!(matches!(
            Setup::load(&file),
            Err(AppError::SetupUnreadable(_))
        ));
        fs::write(&file, br#"{"version":99,"outputs":[]}"#).unwrap();
        assert!(matches!(Setup::load(&file), Err(AppError::SetupTooNew)));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn fields_missing_in_a_file_get_their_defaults() {
        let dir = scratch("defaults");
        let file = dir.join("abend.srproj");
        fs::write(&file, br#"{"version":1,"outputs":[{"name":"Links"},{}]}"#).unwrap();
        let setup = Setup::load(&file).unwrap();
        assert_eq!(setup.master, 0);
        assert_eq!(setup.outputs[0].name.as_deref(), Some("Links"));
        assert_eq!(setup.outputs[0].device, AUTO_DEVICE);
        assert_eq!(setup.outputs[1], OutputSetup::default());
        fs::remove_dir_all(&dir).unwrap();
    }
}
