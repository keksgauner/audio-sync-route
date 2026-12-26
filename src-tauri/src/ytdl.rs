//! What the user sets for yt-dlp: whose cookies it takes, and further
//! arguments. It applies to every start of yt-dlp, the app's own and those
//! of mpv, from the moment it is set.

use std::sync::{Mutex, PoisonError};

/// The browsers yt-dlp can take cookies from.
pub const BROWSERS: [&str; 9] = [
    "firefox", "chrome", "chromium", "edge", "brave", "opera", "vivaldi", "safari", "whale",
];

static ARGUMENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Splits a line of arguments at blanks; a part in double quotes stays whole.
pub fn split(line: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut part = String::new();
    let (mut quoted, mut any) = (false, false);
    for c in line.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any || !part.is_empty() {
                    parts.push(std::mem::take(&mut part));
                }
                any = false;
            }
            c => part.push(c),
        }
    }
    if any || !part.is_empty() {
        parts.push(part);
    }
    parts
}

/// The arguments for a browser's cookies and the user's further ones. A
/// browser yt-dlp does not know is left out.
pub fn arguments_of(cookies: &str, further: &str) -> Vec<String> {
    let mut arguments = Vec::new();
    if BROWSERS.contains(&cookies) {
        arguments.extend(["--cookies-from-browser".to_string(), cookies.to_string()]);
    }
    arguments.extend(split(further));
    arguments
}

/// Sets what every start of yt-dlp gets from now on.
pub fn set(cookies: &str, further: &str) {
    *ARGUMENTS.lock().unwrap_or_else(PoisonError::into_inner) = arguments_of(cookies, further);
}

/// What the user wants yt-dlp to be started with.
pub fn arguments() -> Vec<String> {
    ARGUMENTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// The same for mpv, which hands options to yt-dlp as `name=value`:
/// `--cookies-from-browser firefox` becomes `cookies-from-browser=firefox`.
pub fn raw_options(arguments: &[String]) -> Vec<String> {
    let mut options = Vec::new();
    let mut rest = arguments.iter().peekable();
    while let Some(argument) = rest.next() {
        let Some(name) = argument.strip_prefix("--") else {
            continue;
        };
        let option = match name.split_once('=') {
            Some((name, value)) => format!("{name}={value}"),
            None => match rest.next_if(|next| !next.starts_with('-')) {
                Some(value) => format!("{name}={value}"),
                None => format!("{name}="),
            },
        };
        options.push(format!("--ytdl-raw-options-append={option}"));
    }
    options
}

/// The error for what a site or yt-dlp gave as the reason. A site that
/// refuses is told apart: there the user can do something about it.
pub fn failed(why: String) -> crate::error::AppError {
    let refused = [
        "403",
        "JavaScript runtime",
        "Sign in to confirm",
        "not a bot",
    ]
    .iter()
    .any(|sign| why.contains(sign));
    if refused {
        crate::error::AppError::SiteRefused(why)
    } else {
        crate::error::AppError::SiteFailed(why)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_split_at_blanks_but_not_inside_quotes() {
        assert_eq!(split("  --a  b "), ["--a", "b"]);
        assert_eq!(
            split(r#"--cookies "C:\My Files\c.txt" -4"#),
            ["--cookies", r"C:\My Files\c.txt", "-4"]
        );
        assert_eq!(split(r#"--x """#), ["--x", ""]);
        assert!(split("   ").is_empty());
    }

    #[test]
    fn cookies_come_only_from_a_browser_yt_dlp_knows() {
        assert_eq!(
            arguments_of("firefox", "--js-runtimes node"),
            ["--cookies-from-browser", "firefox", "--js-runtimes", "node"]
        );
        assert!(arguments_of("", "").is_empty());
        assert!(arguments_of("firefox --exec x", "").is_empty());
    }

    #[test]
    fn a_site_that_refuses_is_told_from_other_failures() {
        use crate::error::AppError;
        let refused = "ERROR: unable to download video data: HTTP Error 403: Forbidden";
        assert!(matches!(
            failed(refused.to_string()),
            AppError::SiteRefused(_)
        ));
        assert!(matches!(
            failed("Video unavailable".to_string()),
            AppError::SiteFailed(_)
        ));
    }

    #[test]
    fn mpv_gets_the_same_as_names_with_values() {
        let arguments = arguments_of("firefox", "--js-runtimes=node --no-check-certificates -4 x");
        assert_eq!(
            raw_options(&arguments),
            [
                "--ytdl-raw-options-append=cookies-from-browser=firefox",
                "--ytdl-raw-options-append=js-runtimes=node",
                "--ytdl-raw-options-append=no-check-certificates=",
            ]
        );
    }
}
