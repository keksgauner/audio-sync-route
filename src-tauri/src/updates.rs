//! Tells whether a newer version of the app has been released, and installs it
//! when the user says so. The release is asked for at GitHub; the installer
//! comes from there too and must carry the project's signature.

use std::time::Duration;

use serde::Serialize;
use tauri::AppHandle;
use tauri_plugin_updater::UpdaterExt;

use crate::error::{AppError, Result};

/// The project's page.
pub const PROJECT: &str = "https://github.com/keksgauner/video-audio-sync-route";
/// Where GitHub tells the newest release that is published.
const LATEST: &str =
    "https://api.github.com/repos/keksgauner/video-audio-sync-route/releases/latest";
const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Update {
    /// The version running.
    pub current: String,
    /// The newest one released.
    pub latest: String,
    pub newer: bool,
    /// The app can install it by itself: it came from one of the project's
    /// installers, so it is known which one to fetch.
    pub installable: bool,
    /// The page of that release.
    pub url: String,
}

/// The numbers of a version such as `v1.2.3` or `1.2`; missing ones count as 0.
fn numbers(version: &str) -> Option<[u64; 3]> {
    let plain = version.trim().trim_start_matches(['v', 'V']);
    // What follows a `-` or `+` names a preview or a build, not a version.
    let plain = plain.split(['-', '+']).next()?;
    let mut parts = plain.split('.');
    let mut numbers = [0; 3];
    for number in &mut numbers {
        match parts.next() {
            Some(part) => *number = part.parse().ok()?,
            None => break,
        }
    }
    parts.next().is_none().then_some(numbers)
}

/// Whether `latest` is a later version than `current`. Versions that cannot
/// be read are never taken for news.
pub fn is_newer(current: &str, latest: &str) -> bool {
    match (numbers(current), numbers(latest)) {
        (Some(current), Some(latest)) => latest > current,
        _ => false,
    }
}

/// What GitHub's answer says about the newest release, seen from `current`.
fn read(current: &str, answer: &str) -> Option<Update> {
    let answer: serde_json::Value = serde_json::from_str(answer).ok()?;
    let latest = answer.get("tag_name")?.as_str()?;
    numbers(latest)?;
    let url = answer
        .get("html_url")
        .and_then(|url| url.as_str())
        // Only ever a page of the project, whatever the answer says.
        .filter(|url| url.starts_with("https://github.com/"))
        .map_or_else(|| format!("{PROJECT}/releases"), str::to_string);
    Some(Update {
        current: current.to_string(),
        latest: latest.trim_start_matches(['v', 'V']).to_string(),
        newer: is_newer(current, latest),
        installable: tauri::utils::platform::bundle_type().is_some(),
        url,
    })
}

/// Asks GitHub for the newest release.
pub fn check(current: &str) -> Result<Update> {
    let failed = |why: String| AppError::Download(why);
    let answer = ureq::AgentBuilder::new()
        .timeout(TIMEOUT)
        .build()
        .get(LATEST)
        .set("Accept", "application/vnd.github+json")
        .set("User-Agent", "video-audio-sync-route")
        .call()
        .map_err(|error| failed(error.to_string()))?
        .into_string()
        .map_err(|error| failed(error.to_string()))?;
    read(current, &answer).ok_or(AppError::BadDownload)
}

/// How much of the installer is there, 0 to 100. 100 while the length is not known.
fn percent(received: u64, total: Option<u64>) -> u8 {
    match total {
        Some(total) if total > 0 => (received.min(total) * 100 / total) as u8,
        _ => 100,
    }
}

/// Fetches the newest version, checks its signature and installs it. On
/// Windows the app ends here, after `before_exit`, and its installer starts
/// the new one; on Linux the caller has to start it.
pub async fn install(
    app: &AppHandle,
    progress: impl Fn(u8) + Send,
    before_exit: impl Fn() + Send + Sync + 'static,
) -> Result<()> {
    let failed = |error: tauri_plugin_updater::Error| AppError::UpdateFailed(error.to_string());
    let update = app
        .updater_builder()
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

    #[test]
    fn later_versions_are_news() {
        assert!(is_newer("1.1.0", "v1.2.0"));
        assert!(is_newer("1.9.9", "2.0.0"));
        assert!(is_newer("1.2.0", "1.2.1"));
        assert!(is_newer("1.2", "1.2.1"));
        assert!(is_newer("1.9.0", "1.10.0"));
        assert!(!is_newer("1.2.0", "v1.2.0"));
        assert!(!is_newer("1.2.1", "1.2.0"));
        assert!(!is_newer("1.2.0", "1.2.0-beta.1"));
        assert!(!is_newer("1.2.0", "nightly"));
        assert!(!is_newer("1.2.0", "1.2.3.4"));
        assert!(!is_newer("", "1.0.0"));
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
        let update = read("1.2.0", answer).unwrap();
        assert!(update.newer);
        assert_eq!(update.latest, "1.3.0");
        assert!(update.url.ends_with("/releases/tag/v1.3.0"));

        // A link elsewhere is not passed on.
        let update = read(
            "1.3.0",
            r#"{"tag_name":"v1.3.0","html_url":"https://example.org/x"}"#,
        )
        .unwrap();
        assert!(!update.newer);
        assert_eq!(update.url, format!("{PROJECT}/releases"));

        assert_eq!(read("1.2.0", r#"{"message":"Not Found"}"#), None);
        assert_eq!(read("1.2.0", "<html>"), None);
    }
}
