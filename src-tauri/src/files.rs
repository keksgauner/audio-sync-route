//! Folder listings for the remote control, which has no native file dialog.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::error::{AppError, Result};

/// File types offered for playback.
const MEDIA_EXTENSIONS: [&str; 18] = [
    "mkv", "mp4", "m4v", "mov", "avi", "webm", "ts", "mp3", "m4a", "aac", "flac", "wav", "ogg",
    "opus", "ac3", "dts", "mka", "wma",
];

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirListing {
    pub path: String,
    pub parent: Option<String>,
    pub entries: Vec<DirEntry>,
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

pub(crate) fn is_media(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| MEDIA_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Folders and playable files in `path` (the home folder if `None`), folders
/// first, hidden entries left out.
pub fn list_dir(path: Option<&Path>) -> Result<DirListing> {
    let dir = path.map(Path::to_path_buf).unwrap_or_else(home_dir);
    let unreadable = || AppError::Folder(dir.display().to_string());
    let dir = dir.canonicalize().map_err(|_| unreadable())?;
    let mut entries: Vec<DirEntry> = std::fs::read_dir(&dir)
        .map_err(|_| unreadable())?
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let name = path.file_name()?.to_string_lossy().into_owned();
            let is_dir = path.is_dir();
            if name.starts_with('.') || !(is_dir || is_media(&path)) {
                return None;
            }
            Some(DirEntry {
                name,
                path: path.display().to_string(),
                is_dir,
            })
        })
        .collect();
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(DirListing {
        path: dir.display().to_string(),
        parent: dir.parent().map(|p| p.display().to_string()),
        entries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "audio-sync-route-test-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn lists_folders_first_and_only_media_files() {
        let dir = scratch("list");
        fs::create_dir(dir.join("Serien")).unwrap();
        fs::create_dir(dir.join(".versteckt")).unwrap();
        for file in ["b.MKV", "a.mp3", "notiz.txt", ".geheim.mp4"] {
            fs::write(dir.join(file), b"").unwrap();
        }
        let listing = list_dir(Some(&dir)).unwrap();
        let names: Vec<&str> = listing.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Serien", "a.mp3", "b.MKV"]);
        assert!(listing.entries[0].is_dir);
        assert!(!listing.entries[1].is_dir);
        assert!(listing.parent.is_some());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_folder_is_an_error() {
        let dir = scratch("missing").join("gibt-es-nicht");
        assert!(matches!(list_dir(Some(&dir)), Err(AppError::Folder(_))));
    }

    #[test]
    fn defaults_to_the_home_folder() {
        assert!(list_dir(None).is_ok());
    }
}
