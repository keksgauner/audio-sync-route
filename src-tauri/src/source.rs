//! What an output plays: a local file or a network stream.

use std::path::{Path, PathBuf};

use crate::error::{AppError, Result};

/// Network protocols that may be opened. Everything else mpv understands
/// (`av://`, `edl://`, `memory://`, devices, …) stays out of reach, because the
/// source can come from another machine through the remote control.
const STREAM_SCHEMES: [&str; 11] = [
    "http", "https", "rtsp", "rtsps", "rtmp", "rtmps", "rtp", "udp", "srt", "mms", "mmsh",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    File(PathBuf),
    Stream(String),
}

impl Source {
    /// Reads what the user entered: an address with `scheme://` is a stream,
    /// anything else a path.
    pub fn parse(text: &str) -> Result<Self> {
        let text = text.trim();
        if text.is_empty() || text.chars().any(char::is_control) {
            return Err(AppError::BadSource);
        }
        let Some((scheme, rest)) = text.split_once("://") else {
            return Ok(Self::File(PathBuf::from(text)));
        };
        let scheme = scheme.to_ascii_lowercase();
        if !STREAM_SCHEMES.contains(&scheme.as_str()) {
            return Err(AppError::UnsupportedStream(scheme));
        }
        if rest.is_empty() || rest.starts_with('/') {
            return Err(AppError::BadSource);
        }
        Ok(Self::Stream(format!("{scheme}://{rest}")))
    }

    pub fn file(path: &Path) -> Self {
        Self::File(path.to_path_buf())
    }

    pub fn is_stream(&self) -> bool {
        matches!(self, Self::Stream(_))
    }

    /// What mpv is asked to open.
    pub fn location(&self) -> String {
        match self {
            // A relative path must not be mistaken for an option or for stdin (`-`).
            Self::File(path) if path.is_relative() => {
                Path::new(".").join(path).display().to_string()
            }
            Self::File(path) => path.display().to_string(),
            Self::Stream(url) => url.clone(),
        }
    }

    /// The address as the user gave it, for display and for loading it again.
    pub fn text(&self) -> String {
        match self {
            Self::File(path) => path.display().to_string(),
            Self::Stream(url) => url.clone(),
        }
    }

    /// A short name: the file name, or for a stream its host and last path part,
    /// without query, credentials or port.
    pub fn name(&self) -> String {
        match self {
            Self::File(path) => path.file_name().map_or_else(
                || path.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            ),
            Self::Stream(url) => stream_name(url),
        }
    }
}

fn stream_name(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    // Credentials in the address must not end up on screen.
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let host = if host.starts_with('[') {
        host.split_once(']').map_or(host, |(v6, _)| &v6[1..])
    } else {
        host.split(':').next().unwrap_or(host)
    };
    match path.rsplit('/').find(|part| !part.is_empty()) {
        Some(last) => format!("{host} · {last}"),
        None => host.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_files() {
        assert_eq!(
            Source::parse("/filme/film.mkv").unwrap(),
            Source::File("/filme/film.mkv".into())
        );
        assert_eq!(
            Source::parse(r"C:\Filme\film.mkv").unwrap(),
            Source::File(r"C:\Filme\film.mkv".into())
        );
        assert!(!Source::parse("/filme/film.mkv").unwrap().is_stream());
    }

    #[test]
    fn network_addresses_are_streams() {
        for url in [
            "https://example.org/film/master.m3u8",
            "http://192.168.1.5:8080/live",
            "rtsp://kamera.local/stream1",
            "srt://example.org:9000",
        ] {
            assert_eq!(
                Source::parse(url).unwrap(),
                Source::Stream(url.to_string()),
                "{url}"
            );
        }
        // Surrounding blanks from pasting and an upper-case scheme are fine.
        assert_eq!(
            Source::parse("  HTTPS://example.org/a.mp4\n").unwrap(),
            Source::Stream("https://example.org/a.mp4".to_string())
        );
    }

    #[test]
    fn other_protocols_are_refused() {
        for url in [
            "av://lavfi:sine",
            "file:///etc/passwd",
            "edl://a.mkv",
            "memory://x",
            "dvd://1",
            "ytdl://abc",
        ] {
            assert!(
                matches!(Source::parse(url), Err(AppError::UnsupportedStream(_))),
                "{url}"
            );
        }
    }

    #[test]
    fn nonsense_is_refused() {
        for text in ["", "   ", "https://", "http:///pfad", "/a\nb.mkv"] {
            assert!(
                matches!(Source::parse(text), Err(AppError::BadSource)),
                "{text:?}"
            );
        }
    }

    #[test]
    fn relative_paths_cannot_become_options() {
        assert_eq!(Source::File("-".into()).location(), "./-");
        assert_eq!(
            Source::File("--script=x.lua".into()).location(),
            "./--script=x.lua"
        );
        assert_eq!(Source::File("/a/b.mkv".into()).location(), "/a/b.mkv");
    }

    #[test]
    fn names_are_short_and_hide_credentials() {
        assert_eq!(Source::File("/filme/film.mkv".into()).name(), "film.mkv");
        let name = |url: &str| Source::parse(url).unwrap().name();
        assert_eq!(
            name("https://cdn.example.org/a/b/master.m3u8?token=geheim"),
            "cdn.example.org · master.m3u8"
        );
        assert_eq!(
            name("https://nutzer:passwort@example.org:8443/live/"),
            "example.org · live"
        );
        assert_eq!(name("rtsp://kamera.local"), "kamera.local");
        assert_eq!(name("http://[::1]:8080/x.mp3"), "::1 · x.mp3");
    }
}
