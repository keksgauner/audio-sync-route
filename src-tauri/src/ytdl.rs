//! What the user sets for yt-dlp: whose cookies it takes, and further
//! arguments. It applies to every start of yt-dlp, the app's own and those
//! of mpv, from the moment it is set.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

/// The browsers yt-dlp can take cookies from.
pub const BROWSERS: [&str; 9] = [
    "firefox", "chrome", "chromium", "edge", "brave", "opera", "vivaldi", "safari", "whale",
];

/// Services whose films and music are all copy-protected. yt-dlp does not say
/// so of every one of them; of some it would fetch the trailer on the page.
const PROTECTED_SITES: [&str; 19] = [
    "netflix.com",
    "disneyplus.com",
    "primevideo.com",
    "hulu.com",
    "max.com",
    "hbomax.com",
    "paramountplus.com",
    "peacocktv.com",
    "tv.apple.com",
    "music.apple.com",
    "crunchyroll.com",
    "dazn.com",
    "wowtv.de",
    "skyshowtime.com",
    "open.spotify.com",
    "tidal.com",
    "deezer.com",
    "music.amazon.com",
    "music.amazon.de",
];

/// Whether `url` belongs to a service that only plays in a browser or its own app.
pub fn is_protected_site(url: &str) -> bool {
    let Some((_, rest)) = url.split_once("://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    // Without a login and a port in front of and behind the name.
    let host = host.rsplit('@').next().unwrap_or_default();
    let host = host.split(':').next().unwrap_or_default();
    let host = host.to_ascii_lowercase();
    PROTECTED_SITES.iter().any(|site| {
        host.strip_suffix(site)
            .is_some_and(|before| before.is_empty() || before.ends_with('.'))
    })
}

/// Whether what yt-dlp says means copy protection.
pub fn is_protection(why: &str) -> bool {
    why.contains("DRM")
}

static ARGUMENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The programs yt-dlp can run a site's JavaScript with, which YouTube needs.
/// yt-dlp takes the best there is but looks only for Deno by itself. Of
/// options that come several times mpv keeps the last, so Node.js stands there.
pub const RUNTIMES: [&str; 4] = ["deno", "bun", "quickjs", "node"];
/// The first yt-dlp that knows these options; an older one would refuse to start.
const KNOWS_RUNTIMES: &str = "2025.11.12";

/// The runtime the user chose, empty for any; and whether yt-dlp may fetch its
/// scripts for YouTube from its own project if they are not installed.
static JAVASCRIPT: Mutex<(String, bool)> = Mutex::new((String::new(), false));

/// Whether each yt-dlp asked so far knows the options for JavaScript.
static KNOWN: Mutex<Option<HashMap<PathBuf, bool>>> = Mutex::new(None);

/// Sets what runs a site's JavaScript from now on.
pub fn set_javascript(runtime: &str, fetches_scripts: bool) {
    *JAVASCRIPT.lock().unwrap_or_else(PoisonError::into_inner) =
        (runtime.to_string(), fetches_scripts);
}

/// Has every yt-dlp asked again what it knows.
pub fn forget_known() {
    *KNOWN.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

fn javascript_of(runtime: &str, fetches_scripts: bool) -> Vec<String> {
    let mut arguments = Vec::new();
    if RUNTIMES.contains(&runtime) {
        arguments.extend(["--no-js-runtimes", "--js-runtimes", runtime]);
    } else {
        for runtime in RUNTIMES {
            arguments.extend(["--js-runtimes", runtime]);
        }
    }
    if fetches_scripts {
        arguments.extend(["--remote-components", "ejs:github"]);
    }
    arguments.into_iter().map(String::from).collect()
}

/// Everything `ytdl` is to be started with: what runs JavaScript, if it is new
/// enough for that, and what the user wants. Asks a new one for its version.
pub fn arguments_for(ytdl: &Path) -> Vec<String> {
    let known = KNOWN
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .and_then(|known| known.get(ytdl).copied());
    let knows = known.unwrap_or_else(|| {
        // Versions are dates, so they compare as text.
        let version = crate::tools::version_of(ytdl);
        let knows = version.is_some_and(|version| version.as_str() >= KNOWS_RUNTIMES);
        KNOWN
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert_default()
            .insert(ytdl.to_path_buf(), knows);
        knows
    });
    let mut all = Vec::new();
    if knows {
        let (runtime, fetches) = JAVASCRIPT
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        all = javascript_of(&runtime, fetches);
    }
    all.extend(arguments());
    all
}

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
fn arguments() -> Vec<String> {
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

/// Added to the reason when yt-dlp warned that it could not run YouTube's
/// JavaScript: the error itself only says that there is no video.
pub const NO_JAVASCRIPT: &str = "(n challenge solving failed)";

/// Whether yt-dlp warned that it could not run a site's JavaScript.
pub fn lacks_javascript(said: &str) -> bool {
    said.contains("challenge solving failed") || said.contains("No supported JavaScript runtime")
}

/// The error for what a site or yt-dlp gave as the reason. A site that
/// refuses is told apart: there the user can do something about it.
pub fn failed(why: String) -> crate::error::AppError {
    if why.contains(NO_JAVASCRIPT) {
        return crate::error::AppError::NeedsJavaScript(why);
    }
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
    fn protected_services_are_known_by_their_host() {
        for url in [
            "https://www.netflix.com/watch/1?x=2",
            "https://NETFLIX.com",
            "https://me@open.spotify.com:443/track/1",
        ] {
            assert!(is_protected_site(url), "{url}");
        }
        for url in [
            "https://notnetflix.com/",
            "https://netflix.com.example.org/",
            "https://example.org/netflix.com",
            "https://climax.com/",
            "/film/netflix.com",
        ] {
            assert!(!is_protected_site(url), "{url}");
        }
        assert!(is_protection("ERROR: This video is DRM protected"));
    }

    #[test]
    fn any_runtime_is_taken_unless_one_is_chosen() {
        assert_eq!(
            javascript_of("", false).join(" "),
            "--js-runtimes deno --js-runtimes bun --js-runtimes quickjs --js-runtimes node"
        );
        assert_eq!(
            javascript_of("node", true).join(" "),
            "--no-js-runtimes --js-runtimes node --remote-components ejs:github"
        );
        assert!(!javascript_of("node --exec x", false).contains(&"--no-js-runtimes".to_string()));
        // One that cannot be asked gets no options it may not know.
        assert!(!arguments_for(Path::new("/no/yt-dlp")).contains(&"--js-runtimes".to_string()));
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
