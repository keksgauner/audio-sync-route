//! Tells whether a newer version of the app has been released, and installs it
//! when the user says so. The release is asked for at GitHub; the installer
//! comes from there too and must carry the project's signature.

use std::time::Duration;

use semver::Version;
use serde::Serialize;
use tauri::AppHandle;
use tauri_plugin_updater::UpdaterExt;

use crate::error::{AppError, Result};

/// The project's page.
pub const PROJECT: &str = "https://github.com/keksgauner/video-audio-sync-route";
/// Where GitHub tells the newest release that is published and no preview.
const LATEST: &str =
    "https://api.github.com/repos/keksgauner/video-audio-sync-route/releases/latest";
/// Where it lists the last ones, previews included.
const ALL: &str =
    "https://api.github.com/repos/keksgauner/video-audio-sync-route/releases?per_page=30";
const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Update {
    /// The version running.
    pub current: String,
    /// The newest one released.
    pub latest: String,
    pub newer: bool,
    /// The newest one is a preview, such as `1.4.0-beta.1`.
    pub preview: bool,
    /// The app can install it by itself: it came from one of the project's
    /// installers, so it is known which one to fetch.
    pub installable: bool,
    /// The page of that release.
    pub url: String,
}

/// The version a release is named after, such as `v1.2.3` or `v1.3.0-beta.1`.
fn version_of(release: &serde_json::Value) -> Option<Version> {
    let tag = release.get("tag_name")?.as_str()?;
    Version::parse(tag.trim_start_matches('v')).ok()
}

/// What GitHub's answer says about the newest release, seen from `current`.
/// The answer is one release or a list of them.
fn read(current: &Version, answer: &str) -> Option<Update> {
    let releases = match serde_json::from_str(answer).ok()? {
        serde_json::Value::Array(releases) => releases,
        release => vec![release],
    };
    // By version, not by date: a fix for an old one can come later.
    let (latest, release) = releases
        .iter()
        .filter_map(|release| Some((version_of(release)?, release)))
        .max_by(|(a, _), (b, _)| a.cmp(b))?;
    let url = release
        .get("html_url")
        .and_then(|url| url.as_str())
        // Only ever a page of the project, whatever the answer says.
        .filter(|url| url.starts_with(PROJECT))
        .map_or_else(|| format!("{PROJECT}/releases"), str::to_string);
    Some(Update {
        current: current.to_string(),
        newer: latest > *current,
        preview: !latest.pre.is_empty(),
        latest: latest.to_string(),
        installable: tauri::utils::platform::bundle_type().is_some(),
        url,
    })
}

/// Asks GitHub for the newest release, `previews` included or not.
pub fn check(current: &Version, previews: bool) -> Result<Update> {
    let failed = |why: String| AppError::Download(why);
    let answer = ureq::AgentBuilder::new()
        .timeout(TIMEOUT)
        .build()
        .get(if previews { ALL } else { LATEST })
        .set("Accept", "application/vnd.github+json")
        .set("User-Agent", "video-audio-sync-route")
        .call()
        .map_err(|error| failed(error.to_string()))?
        .into_string()
        .map_err(|error| failed(error.to_string()))?;
    read(current, &answer).ok_or(AppError::BadDownload)
}

/// Where a release tells the updater about its installers.
fn manifest_of(version: &str) -> String {
    format!("{PROJECT}/releases/download/v{version}/latest.json")
}

/// How much of the installer is there, 0 to 100. 100 while the length is not known.
fn percent(received: u64, total: Option<u64>) -> u8 {
    match total {
        Some(total) if total > 0 => (received.min(total) * 100 / total) as u8,
        _ => 100,
    }
}

/// Fetches the version `found`, checks its signature and installs it. On
/// Windows the app ends here, after `before_exit`, and its installer starts
/// the new one; on Linux the caller has to start it.
pub async fn install(
    app: &AppHandle,
    found: &Update,
    progress: impl Fn(u8) + Send,
    before_exit: impl Fn() + Send + Sync + 'static,
) -> Result<()> {
    let failed = |error: tauri_plugin_updater::Error| AppError::UpdateFailed(error.to_string());
    let manifest = manifest_of(&found.latest)
        .parse()
        .map_err(|_| AppError::BadDownload)?;
    let update = app
        .updater_builder()
        .endpoints(vec![manifest])
        .map_err(failed)?
        .on_before_exit(before_exit)
        .build()
        .map_err(failed)?
        .check()
        .await
        .map_err(failed)?
        .ok_or(AppError::NoUpdate)?;
    let (mut received, mut shown) = (0, None);
    let installer = update
        .download(
            |chunk, total| {
                received += chunk as u64;
                let now = percent(received, total);
                if shown != Some(now) {
                    shown = Some(now);
                    progress(now);
                }
            },
            || {},
        )
        .await
        .map_err(failed)?;
    // Waits for the system's question for the password with a package.
    tauri::async_runtime::spawn_blocking(move || update.install(installer))
        .await
        .map_err(|error| AppError::Internal(error.to_string()))?
        .map_err(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    fn release(tag: &str) -> String {
        format!(r#"{{"tag_name":"{tag}","html_url":"{PROJECT}/releases/tag/{tag}"}}"#)
    }

    #[test]
    fn later_versions_are_news() {
        let newer = |current, latest| {
            read(&version(current), &release(latest)).is_some_and(|update| update.newer)
        };
        assert!(newer("1.1.0", "v1.2.0"));
        assert!(newer("1.9.9", "v2.0.0"));
        assert!(newer("1.9.0", "v1.10.0"));
        assert!(!newer("1.2.0", "v1.2.0"));
        assert!(!newer("1.2.1", "v1.2.0"));
        assert!(!newer("1.2.0", "nightly"));
        assert!(!newer("1.2.0", "v1.2.0-beta.1"));
        // From a preview to the next one, and to the finished version.
        assert!(newer("1.2.0-beta.2", "v1.2.0-beta.10"));
        assert!(newer("1.2.0-beta.2", "v1.2.0"));
    }

    #[test]
    fn the_latest_of_several_is_taken() {
        let list = |tags: &[&str]| {
            let all: Vec<_> = tags.iter().map(|tag| release(tag)).collect();
            format!("[{}]", all.join(","))
        };
        let answer = list(&["v1.3.5", "v1.4.0-beta.2", "v1.4.0-beta.1", "test"]);
        let update = read(&version("1.3.4"), &answer).unwrap();
        assert_eq!(update.latest, "1.4.0-beta.2");
        assert!(update.newer && update.preview);
        assert!(update.url.ends_with("/v1.4.0-beta.2"));

        let answer = list(&["v1.4.0", "v1.4.0-beta.2"]);
        let update = read(&version("1.4.0-beta.2"), &answer).unwrap();
        assert_eq!(update.latest, "1.4.0");
        assert!(update.newer && !update.preview);
        assert_eq!(read(&version("1.4.0"), "[]"), None);
    }

    #[test]
    fn the_installers_are_looked_for_at_that_release() {
        assert_eq!(
            manifest_of("1.4.0-beta.1"),
            format!("{PROJECT}/releases/download/v1.4.0-beta.1/latest.json")
        );
    }

    #[test]
    fn progress_stays_between_0_and_100() {
        assert_eq!(percent(0, Some(200)), 0);
        assert_eq!(percent(99, Some(200)), 49);
        assert_eq!(percent(300, Some(200)), 100);
        assert_eq!(percent(5, None), 100);
        assert_eq!(percent(5, Some(0)), 100);
    }

    #[test]
    fn the_answer_names_version_and_page() {
        let answer = r#"{"tag_name":"v1.3.0","html_url":"https://github.com/keksgauner/video-audio-sync-route/releases/tag/v1.3.0"}"#;
        let update = read(&version("1.2.0"), answer).unwrap();
        assert!(update.newer);
        assert_eq!(update.latest, "1.3.0");
        assert!(update.url.ends_with("/releases/tag/v1.3.0"));

        // A link elsewhere is not passed on.
        let update = read(
            &version("1.3.0"),
            r#"{"tag_name":"v1.3.0","html_url":"https://example.org/x"}"#,
        )
        .unwrap();
        assert!(!update.newer);
        assert_eq!(update.url, format!("{PROJECT}/releases"));

        assert_eq!(read(&version("1.2.0"), r#"{"message":"Not Found"}"#), None);
        assert_eq!(read(&version("1.2.0"), "<html>"), None);
    }
}
