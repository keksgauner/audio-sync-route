//! REST interface and remote control for the local network. It serves the same
//! UI as the app window and maps each route onto a `Player` call.
//!
//! Without the optional login whoever can reach the port can control playback
//! and list folders. It is therefore off until the user switches it on. HTTPS is
//! optional as well (see `tls`). Playing the
//! sound in the browser is a further switch of its own, off as well.

use std::io::Read;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use serde::Serialize;
use serde_json::{Value, json};
use tiny_http::{Header, Method, Response, Server, StatusCode};

use crate::error::AppError;
use crate::files;
use crate::growing::Content;
use crate::lang::Lang;
use crate::log;
use crate::login::{self, Gate, Login};
use crate::player::Player;
use crate::throttle::Throttled;
use crate::tls::{FileError, Front, Identity, Source};

pub const DEFAULT_PORT: u16 = 7420;
/// Lower ports need special rights on Linux.
pub const MIN_PORT: u16 = 1024;

/// Where the remote control listens: on one of this machine's addresses, or
/// on all of them, and on which port.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Endpoint {
    pub address: IpAddr,
    pub port: u16,
    pub https: bool,
}

impl Default for Endpoint {
    fn default() -> Self {
        Self {
            address: Self::EVERY_ADDRESS,
            port: DEFAULT_PORT,
            https: false,
        }
    }
}

impl Endpoint {
    /// Stands for all addresses of this machine.
    pub const EVERY_ADDRESS: IpAddr = IpAddr::V4(Ipv4Addr::UNSPECIFIED);

    /// Checks what the user entered. An empty address means all of them.
    pub fn parse(address: &str, port: u32) -> Result<Self, AppError> {
        let address = match address.trim() {
            "" => Self::EVERY_ADDRESS,
            text => text
                .parse()
                .map_err(|_| AppError::BadAddress(text.to_string()))?,
        };
        let port = u16::try_from(port)
            .ok()
            .filter(|port| *port >= MIN_PORT)
            .ok_or(AppError::BadPort(port))?;
        Ok(Self {
            address,
            port,
            https: false,
        })
    }

    pub fn with_https(self, https: bool) -> Self {
        Self { https, ..self }
    }

    fn socket(self) -> SocketAddr {
        SocketAddr::new(self.address, self.port)
    }

    /// The address to type into a browser, if there is one.
    fn url(self) -> Option<String> {
        let host = if self.address.is_unspecified() {
            lan_address()?
        } else {
            self.address
        };
        let scheme = if self.https { "https" } else { "http" };
        Some(format!("{scheme}://{}/", SocketAddr::new(host, self.port)))
    }
}
const WORKERS: usize = 4;
const MAX_BODY_BYTES: u64 = 64 * 1024;

/// Looks up a file of the bundled UI by its path; gives content and MIME type.
pub type Assets = Arc<dyn Fn(&str) -> Option<(Vec<u8>, String)> + Send + Sync>;

pub struct ApiRequest<'a> {
    pub method: &'a str,
    /// Path and query, e.g. `/api/files?path=%2Fhome`.
    pub url: &'a str,
    pub body: &'a str,
    pub origin: Option<&'a str>,
    pub host: Option<&'a str>,
    /// The `Range` header: which part of a file the browser wants.
    pub range: Option<&'a str>,
}

#[derive(Debug)]
pub struct ApiResponse {
    pub status: u16,
    pub content_type: String,
    pub body: Vec<u8>,
    /// A file to send in place of `body`: the sound for a listening browser.
    pub file: Option<FilePart>,
}

/// The part of a file a browser asked for. Too large to hold in memory, and
/// maybe still being written.
#[derive(Debug)]
pub struct FilePart {
    pub content: Content,
    pub start: u64,
    pub length: u64,
    /// Length of the whole file.
    pub total: u64,
    /// The address stands for this content, so the browser may keep it.
    pub keep: bool,
}

/// Files being sent at the same time; a browser fetches as it plays, so one
/// can take as long as the film. More than this many are turned away.
const MAX_FILE_SENDS: usize = 64;
static FILE_SENDS: AtomicUsize = AtomicUsize::new(0);

/// What a `Range` header asks of a file of `total` bytes.
#[derive(Debug, PartialEq, Eq)]
enum Wanted {
    Whole,
    /// First and last byte, both within the file.
    Part(u64, u64),
    /// Nothing of the file lies in the range.
    Nothing,
}

/// Reads `bytes=a-b`, `bytes=a-` and `bytes=-n`. Anything else, several
/// ranges included, is answered with the whole file, as the standard allows.
fn wanted(range: Option<&str>, total: u64) -> Wanted {
    let Some((first, last)) = range
        .and_then(|range| range.trim().strip_prefix("bytes="))
        .filter(|spec| !spec.contains(','))
        .and_then(|spec| spec.split_once('-'))
    else {
        return Wanted::Whole;
    };
    let (first, last) = (first.trim(), last.trim());
    let number = |text: &str| text.parse::<u64>().ok();
    match (first.is_empty(), last.is_empty()) {
        // The last `n` bytes.
        (true, false) => match number(last) {
            Some(0) => Wanted::Nothing,
            Some(count) if total > 0 => Wanted::Part(total.saturating_sub(count), total - 1),
            Some(_) => Wanted::Nothing,
            None => Wanted::Whole,
        },
        (false, _) => {
            let Some(start) = number(first) else {
                return Wanted::Whole;
            };
            if start >= total {
                return Wanted::Nothing;
            }
            let end = if last.is_empty() {
                total - 1
            } else {
                match number(last) {
                    Some(end) if end >= start => end.min(total - 1),
                    _ => return Wanted::Whole,
                }
            };
            Wanted::Part(start, end)
        }
        (true, true) => Wanted::Whole,
    }
}

/// The sound file a browser plays along with, or the part of it asked for.
fn listen_response(player: &Player, name: &str, range: Option<&str>) -> ApiResponse {
    match player.listen_file(name) {
        Some(content) => file_response(content, "audio/wav", range, true),
        None => error_response(ApiError::NotFound, player.language()),
    }
}

/// The film of the main output, for a browser that shows the picture.
fn picture_response(player: &Player, range: Option<&str>) -> ApiResponse {
    match player.picture_file() {
        Some((content, kind)) => file_response(content, kind, range, false),
        None => error_response(ApiError::NotFound, player.language()),
    }
}

/// The part of `content` that `range` asks for. With `keep` the browser may
/// use what it has got once more.
pub(crate) fn file_response(
    content: Content,
    content_type: &str,
    range: Option<&str>,
    keep: bool,
) -> ApiResponse {
    let total = content.total();
    let (status, start, length) = match wanted(range, total) {
        Wanted::Whole => (200, 0, total),
        Wanted::Part(start, end) => (206, start, end - start + 1),
        Wanted::Nothing => (416, 0, 0),
    };
    ApiResponse {
        status,
        content_type: content_type.to_string(),
        body: Vec::new(),
        file: Some(FilePart {
            content,
            start,
            length,
            total,
            keep,
        }),
    }
}

enum ApiError {
    /// The body is not JSON.
    BadJson,
    /// A field of the body, by its name, is missing or of the wrong type.
    BadField(String),
    NotFound,
    Forbidden,
    /// Steering is kept to the computer.
    Locked,
    /// Files may not be sent.
    UploadOff,
    /// Too many files are being sent at once, or the length is missing.
    UploadRefused,
    /// Larger than the user allows, that many bytes.
    UploadTooLarge(u64),
    App(AppError),
}

impl From<AppError> for ApiError {
    fn from(error: AppError) -> Self {
        Self::App(error)
    }
}

type ApiResult = Result<Value, ApiError>;

fn to_json<T: Serialize>(value: T) -> ApiResult {
    serde_json::to_value(value).map_err(|e| ApiError::App(AppError::Internal(e.to_string())))
}

fn parse_body(body: &str) -> Result<Value, ApiError> {
    serde_json::from_str(body).map_err(|_| ApiError::BadJson)
}

fn missing(key: &str) -> ApiError {
    ApiError::BadField(key.to_string())
}

fn text<'a>(body: &'a Value, key: &str) -> Result<&'a str, ApiError> {
    body.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| missing(key))
}

fn number(body: &Value, key: &str) -> Result<f64, ApiError> {
    body.get(key)
        .and_then(Value::as_f64)
        .ok_or_else(|| missing(key))
}

fn flag(body: &Value, key: &str) -> Result<bool, ApiError> {
    body.get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| missing(key))
}

fn slot_index(segment: &str) -> Result<usize, ApiError> {
    segment.parse().map_err(|_| ApiError::NotFound)
}

/// Decodes `%XX` and `+` in a query value.
pub fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                if let (Some(high), Some(low)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                    out.push((high * 16 + low) as u8);
                    i += 3;
                    continue;
                }
                out.push(b'%');
            }
            b'+' => out.push(b' '),
            other => out.push(other),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_value(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|pair| {
        let (name, value) = pair.split_once('=')?;
        (name == key).then(|| percent_decode(value))
    })
}

/// A page on another site must not be able to steer the player through the
/// user's browser. Browsers name the calling site in `Origin`; other clients
/// (curl, scripts) send none.
fn same_origin(request: &ApiRequest) -> bool {
    match (request.origin, request.host) {
        (None, _) => true,
        (Some(origin), Some(host)) => origin
            .split_once("://")
            .is_some_and(|(_, authority)| authority == host),
        (Some(_), None) => false,
    }
}

fn api(player: &Player, request: &ApiRequest, segments: &[&str], query: &str) -> ApiResult {
    if request.method != "GET" && !same_origin(request) {
        return Err(ApiError::Forbidden);
    }
    if request.method != "GET" && !player.state().allow_control {
        return Err(ApiError::Locked);
    }
    match (request.method, segments) {
        ("GET", ["state"]) => to_json(player.state()),
        ("GET", ["devices"]) => to_json(player.devices()?),
        ("GET", ["clock"]) => {
            // A linked browser names itself and its output.
            let slot = query_value(query, "slot").and_then(|slot| slot.parse().ok());
            if let (Some(slot), Some(browser)) = (slot, query_value(query, "browser")) {
                player.link(slot, &browser);
            }
            to_json(player.clock())
        }
        ("GET", ["picture", "status"]) => to_json(player.browser_picture()),
        ("GET", ["slots", slot, "listen"]) => to_json(player.listen(slot_index(slot)?)?),
        ("GET", ["slots", slot, "waveform"]) => to_json(player.waveform(slot_index(slot)?)?),
        ("POST", ["devices", "test"]) => {
            let body = parse_body(request.body)?;
            let melody = body.get("melody").and_then(Value::as_u64).unwrap_or(0);
            player.test_device(text(&body, "name")?, melody as usize)?;
            Ok(Value::Null)
        }
        ("PUT", ["slots", slot, "file"]) => {
            let body = parse_body(request.body)?;
            to_json(player.open(slot_index(slot)?, text(&body, "path")?)?)
        }
        ("DELETE", ["slots", slot, "file"]) => to_json(player.clear(slot_index(slot)?)?),
        ("POST", ["slots"]) => {
            // `{"empty": true}` adds an output without copying the first one's source.
            let empty = serde_json::from_str::<Value>(request.body)
                .ok()
                .and_then(|body| body.get("empty").and_then(Value::as_bool))
                .unwrap_or(false);
            to_json(player.add_slot(!empty)?)
        }
        ("DELETE", ["slots", slot]) => to_json(player.remove_slot(slot_index(slot)?)?),
        ("POST", ["slots", slot, "move"]) => {
            let body = parse_body(request.body)?;
            let to = number(&body, "to")?;
            if to < 0.0 || to.fract() != 0.0 {
                return Err(missing("to"));
            }
            to_json(player.move_slot(slot_index(slot)?, to as usize)?)
        }
        ("PATCH", ["slots", slot]) => {
            let slot = slot_index(slot)?;
            if slot >= player.state().slots.len() {
                return Err(AppError::BadSlot(slot).into());
            }
            let body = parse_body(request.body)?;
            if body.get("track").is_some() {
                let track = body
                    .get("track")
                    .and_then(Value::as_i64)
                    .ok_or_else(|| missing("track"))?;
                player.set_track(slot, track)?;
            }
            if body.get("device").is_some() {
                player.set_device(slot, text(&body, "device")?)?;
            }
            if body.get("name").is_some() {
                player.set_name(slot, text(&body, "name")?)?;
            }
            if body.get("volume").is_some() {
                player.set_volume(slot, number(&body, "volume")?)?;
            }
            if body.get("offsetMs").is_some() {
                player.set_offset(slot, number(&body, "offsetMs")?)?;
            }
            if body.get("muted").is_some() {
                player.set_muted(slot, flag(&body, "muted")?)?;
            }
            if body.get("remoteOnly").is_some() {
                player.set_remote_only(slot, flag(&body, "remoteOnly")?)?;
            }
            to_json(player.state())
        }
        ("PUT", ["master"]) => {
            let slot = number(&parse_body(request.body)?, "slot")?;
            if slot < 0.0 || slot.fract() != 0.0 {
                return Err(missing("slot"));
            }
            to_json(player.set_master(slot as usize)?)
        }
        ("PUT", ["language"]) => {
            let body = parse_body(request.body)?;
            let language =
                Lang::parse(text(&body, "language")?).ok_or_else(|| missing("language"))?;
            to_json(player.set_language(language)?)
        }
        ("PUT", ["waveform"]) => {
            to_json(player.set_show_waveform(flag(&parse_body(request.body)?, "show")?)?)
        }
        ("PUT", ["video"]) => {
            to_json(player.set_show_video(flag(&parse_body(request.body)?, "show")?)?)
        }
        ("POST", ["play"]) => to_json(player.play()?),
        ("POST", ["pause"]) => to_json(player.pause()?),
        ("POST", ["stop"]) => to_json(player.stop()?),
        ("POST", ["seek"]) => to_json(player.seek(number(&parse_body(request.body)?, "seconds")?)?),
        ("POST", ["reset"]) => to_json(player.reset()?),
        ("POST", ["pool"]) => {
            let body = parse_body(request.body)?;
            let sources: Vec<String> = body
                .get("sources")
                .and_then(|sources| serde_json::from_value(sources.clone()).ok())
                .ok_or_else(|| missing("sources"))?;
            to_json(player.add_to_pool(&sources)?)
        }
        ("POST", ["playlist"]) => {
            let body = parse_body(request.body)?;
            let address = body
                .get("address")
                .and_then(Value::as_str)
                .ok_or_else(|| missing("address"))?;
            let limit = body.get("limit").and_then(Value::as_u64).unwrap_or(50);
            let limit = usize::try_from(limit.clamp(1, 200)).unwrap_or(50);
            to_json(json!({ "entries": player.playlist(address, limit)? }))
        }
        ("PUT", ["queue"]) => {
            let body = parse_body(request.body)?;
            let items: Vec<u32> = body
                .get("items")
                .and_then(|items| serde_json::from_value(items.clone()).ok())
                .ok_or_else(|| missing("items"))?;
            to_json(player.set_queue(items)?)
        }
        ("PATCH", ["pool", item]) => {
            let item = item.parse().map_err(|_| ApiError::NotFound)?;
            let body = parse_body(request.body)?;
            let time = |key: &str| body.get(key).and_then(Value::as_f64);
            to_json(player.set_clip(item, time("start"), time("end"))?)
        }
        ("PUT", ["pool", item, "gain"]) => {
            let item = item.parse().map_err(|_| ApiError::NotFound)?;
            let body = parse_body(request.body)?;
            let gain = body
                .get("gain")
                .and_then(Value::as_f64)
                .ok_or_else(|| missing("gain"))?;
            to_json(player.set_gain(item, gain)?)
        }
        ("GET", ["pool", item, "waveform"]) => {
            let item = item.parse().map_err(|_| ApiError::NotFound)?;
            to_json(player.pool_waveform(item)?)
        }
        ("POST", ["pool", item, "retry"]) => {
            let item = item.parse().map_err(|_| ApiError::NotFound)?;
            to_json(player.retry(item)?)
        }
        ("POST", ["next"]) => to_json(player.next()?),
        ("DELETE", ["pool", item]) => {
            let item = item.parse().map_err(|_| ApiError::NotFound)?;
            to_json(player.remove_from_pool(item)?)
        }
        ("PUT", ["slots", slot, "pool"]) => {
            let body = parse_body(request.body)?;
            let item = body
                .get("item")
                .and_then(Value::as_u64)
                .and_then(|item| u32::try_from(item).ok())
                .ok_or_else(|| missing("item"))?;
            let track = match body.get("track") {
                None | Some(Value::Null) => None,
                Some(track) => Some(track.as_i64().ok_or_else(|| missing("track"))?),
            };
            to_json(player.assign(slot_index(slot)?, item, track)?)
        }
        ("DELETE", ["download"]) => {
            player.cancel_download();
            to_json(player.state())
        }
        ("POST", ["pictures"]) => to_json(player.add_picture()?),
        ("DELETE", ["pictures", id]) => {
            let id = id.parse().map_err(|_| ApiError::NotFound)?;
            to_json(player.remove_picture(id)?)
        }
        ("POST", ["skip"]) => {
            let seconds = number(&parse_body(request.body)?, "seconds")?;
            to_json(player.skip(seconds)?)
        }
        ("PUT", ["speed"]) => {
            let speed = number(&parse_body(request.body)?, "speed")?;
            to_json(player.set_speed(speed)?)
        }
        ("PUT", ["quality"]) => {
            let body = parse_body(request.body)?;
            // A number, or `null` for the best there is.
            let limit = |key: &'static str| match body.get(key) {
                None => Ok(None),
                Some(Value::Null) => Ok(Some(None)),
                Some(value) => value
                    .as_u64()
                    .and_then(|value| u32::try_from(value).ok())
                    .map(|value| Some(Some(value)))
                    .ok_or_else(|| missing(key)),
            };
            let (height, sound) = (limit("maxHeight")?, limit("maxSound")?);
            if height.is_none() && sound.is_none() {
                return Err(missing("maxHeight"));
            }
            // The sound first: another picture is then fetched with it.
            if let Some(sound) = sound {
                player.set_max_sound(sound)?;
            }
            if let Some(height) = height {
                player.set_max_height(height)?;
            }
            to_json(player.state())
        }
        ("PUT", ["volume"]) => {
            let volume = number(&parse_body(request.body)?, "volume")?;
            to_json(player.set_general_volume(volume)?)
        }
        ("GET", ["files"]) => {
            let path = query_value(query, "path");
            to_json(files::list_dir(path.as_deref().map(Path::new))?)
        }
        _ => Err(ApiError::NotFound),
    }
}

fn json_response(status: u16, value: &Value) -> ApiResponse {
    ApiResponse {
        status,
        content_type: "application/json".to_string(),
        body: value.to_string().into_bytes(),
        file: None,
    }
}

fn error_response(error: ApiError, lang: Lang) -> ApiResponse {
    let (status, message) = match error {
        ApiError::BadJson => (
            400,
            lang.pick(
                "Der Inhalt ist kein gültiges JSON.",
                "The body is not valid JSON.",
            )
            .to_string(),
        ),
        ApiError::BadField(key) => (
            400,
            match lang {
                Lang::De => format!("Das Feld „{key}“ fehlt oder hat den falschen Typ."),
                Lang::En => format!("The field “{key}” is missing or has the wrong type."),
            },
        ),
        ApiError::NotFound => (
            404,
            lang.pick("Diese Adresse gibt es nicht.", "There is no such address.")
                .to_string(),
        ),
        ApiError::Forbidden => (
            403,
            lang.pick(
                "Aufrufe von fremden Webseiten sind nicht erlaubt.",
                "Calls from other websites are not allowed.",
            )
            .to_string(),
        ),
        ApiError::Locked => (
            403,
            lang.pick(
                "Die Steuerung ist nur am Rechner erlaubt.",
                "Only the computer itself may control playback.",
            )
            .to_string(),
        ),
        ApiError::UploadOff => (
            403,
            lang.pick(
                "Hochladen ist in den Einstellungen der App nicht erlaubt.",
                "Uploading is not allowed in the settings of the app.",
            )
            .to_string(),
        ),
        ApiError::UploadTooLarge(most) => {
            let most = most / 1_000_000_000;
            (
                413,
                match lang {
                    Lang::De => format!("Die Datei ist zu groß. Erlaubt sind höchstens {most} GB."),
                    Lang::En => format!("The file is too large. At most {most} GB are allowed."),
                },
            )
        }
        ApiError::UploadRefused => (
            503,
            lang.pick(
                "Die Datei wird gerade nicht angenommen. Bitte gleich noch einmal versuchen.",
                "The file is not accepted right now. Please try again in a moment.",
            )
            .to_string(),
        ),
        ApiError::App(error) => {
            let status = match error {
                AppError::MpvNotFound
                | AppError::Spawn(_)
                | AppError::Ipc(_)
                | AppError::Protocol(_)
                | AppError::Internal(_) => 500,
                AppError::BadSlot(_) | AppError::BadPoolItem => 404,
                _ => 422,
            };
            (status, error.message(lang))
        }
    };
    json_response(status, &json!({ "error": message }))
}

/// Answers one request: `/api/…` from the player, everything else from the bundled UI.
pub fn handle(player: &Player, assets: &Assets, request: &ApiRequest) -> ApiResponse {
    let (path, query) = request.url.split_once('?').unwrap_or((request.url, ""));
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if let (["api", "listen", name], "GET") = (segments.as_slice(), request.method) {
        return listen_response(player, name, request.range);
    }
    if let (["api", "picture"], "GET") = (segments.as_slice(), request.method) {
        return picture_response(player, request.range);
    }
    if let Some(("api", rest)) = segments.split_first().map(|(first, rest)| (*first, rest)) {
        return match api(player, request, rest, query) {
            Ok(value) => json_response(200, &value),
            Err(error) => error_response(error, player.language()),
        };
    }
    if request.method != "GET" {
        return error_response(ApiError::NotFound, player.language());
    }
    let asset_path = if segments.is_empty() {
        "index.html".to_string()
    } else {
        percent_decode(&segments.join("/"))
    };
    match assets(&asset_path) {
        Some((body, content_type)) => ApiResponse {
            status: 200,
            content_type,
            body,
            file: None,
        },
        None => error_response(ApiError::NotFound, player.language()),
    }
}

fn method_name(method: &Method) -> &'static str {
    match method {
        Method::Get => "GET",
        Method::Post => "POST",
        Method::Put => "PUT",
        Method::Patch => "PATCH",
        Method::Delete => "DELETE",
        _ => "OTHER",
    }
}

/// Whether a request may pass, by its `Authorization` header.
fn may_pass(gate: &Mutex<Gate>, header: Option<&str>) -> bool {
    let login = {
        let gate = lock(gate);
        if let Some(answer) = gate.quick(header) {
            return answer;
        }
        gate.login().clone()
    };
    // Hashing takes a moment; the lock is free meanwhile.
    let passes = header.is_some_and(|header| login::check(&login, header));
    if passes && let Some(header) = header {
        lock(gate).remember(&login, header);
    }
    passes
}

/// Makes the browser ask for name and password.
fn refuse(request: tiny_http::Request) {
    let headers = headers(&[
        (
            "WWW-Authenticate",
            r#"Basic realm="Video Audio Sync Route", charset="UTF-8""#,
        ),
        ("Cache-Control", "no-store"),
    ]);
    let _ = request.respond(Response::new(
        StatusCode(401),
        headers,
        std::io::empty(),
        Some(0),
        None,
    ));
}

/// Files being received at the same time; more are turned away.
const MAX_UPLOADS: usize = 4;
static UPLOADS: AtomicUsize = AtomicUsize::new(0);

/// Whether the request sends a file for the pool, which must not be read into
/// memory like other bodies.
fn is_upload(request: &tiny_http::Request) -> bool {
    let path = request.url().split('?').next().unwrap_or_default();
    *request.method() == Method::Post && path == "/api/pool/upload"
}

/// Takes a file on a thread of its own: it can take minutes.
fn receive_file(mut request: tiny_http::Request, player: &Arc<Player>) {
    let player = Arc::clone(player);
    let receive = move || {
        let count = UPLOADS.fetch_add(1, Ordering::Relaxed);
        let answer = if count < MAX_UPLOADS {
            store_file(&mut request, &player)
        } else {
            Err(ApiError::UploadRefused)
        };
        UPLOADS.fetch_sub(1, Ordering::Relaxed);
        respond(
            request,
            match answer {
                Ok(value) => json_response(200, &value),
                Err(error) => error_response(error, player.language()),
            },
        );
    };
    // Without a thread the request is dropped, which ends it.
    let _ = thread::Builder::new()
        .name("upload".to_string())
        .spawn(receive);
}

fn store_file(request: &mut tiny_http::Request, player: &Player) -> ApiResult {
    let header = |name: &'static str| {
        request
            .headers()
            .iter()
            .find(|h| h.field.equiv(name))
            .map(|h| h.value.as_str())
    };
    let asked = ApiRequest {
        method: "POST",
        url: request.url(),
        body: "",
        origin: header("Origin"),
        host: header("Host"),
        range: None,
    };
    if !same_origin(&asked) {
        return Err(ApiError::Forbidden);
    }
    let state = player.state();
    if !state.allow_control {
        return Err(ApiError::Locked);
    }
    if !state.allow_upload {
        return Err(ApiError::UploadOff);
    }
    let query = request.url().split_once('?').map_or("", |(_, query)| query);
    let name = query_value(query, "name").ok_or_else(|| missing("name"))?;
    let length = request.body_length().ok_or(ApiError::UploadRefused)?;
    if let Some(most) = state.max_upload.filter(|most| length as u64 > *most) {
        return Err(ApiError::UploadTooLarge(most));
    }
    to_json(player.upload(&name, length as u64, &mut Throttled(request.as_reader()))?)
}

/// Sends an answer that is held in memory.
fn respond(request: tiny_http::Request, answer: ApiResponse) {
    let headers = headers(&[
        ("Content-Type", answer.content_type.as_str()),
        ("Cache-Control", "no-store"),
    ]);
    let length = answer.body.len();
    let _ = request.respond(Response::new(
        StatusCode(answer.status),
        headers,
        std::io::Cursor::new(answer.body),
        Some(length),
        None,
    ));
}

fn serve(
    server: &Server,
    stop: &AtomicBool,
    player: &Arc<Player>,
    assets: &Assets,
    gate: &Mutex<Gate>,
) {
    while !stop.load(Ordering::Relaxed) {
        let mut request = match server.recv_timeout(Duration::from_millis(250)) {
            Ok(Some(request)) => request,
            Ok(None) => continue,
            Err(_) => break,
        };
        let authorization = request
            .headers()
            .iter()
            .find(|h| h.field.equiv("Authorization"))
            .map(|h| h.value.as_str().to_string());
        // Before anything else is read or done.
        if !may_pass(gate, authorization.as_deref()) {
            refuse(request);
            continue;
        }
        if is_upload(&request) {
            receive_file(request, player);
            continue;
        }
        let mut body = String::new();
        let _ = request
            .as_reader()
            .take(MAX_BODY_BYTES)
            .read_to_string(&mut body);
        let header = |name: &'static str| {
            request
                .headers()
                .iter()
                .find(|h| h.field.equiv(name))
                .map(|h| h.value.as_str().to_string())
        };
        let (origin, host, range) = (header("Origin"), header("Host"), header("Range"));
        let url = request.url().to_string();
        let answer = handle(
            player,
            assets,
            &ApiRequest {
                method: method_name(request.method()),
                url: &url,
                body: &body,
                origin: origin.as_deref(),
                host: host.as_deref(),
                range: range.as_deref(),
            },
        );
        let Some(part) = answer.file else {
            respond(request, answer);
            continue;
        };
        send_file(request, answer.status, &answer.content_type, part, true);
    }
}

fn headers(pairs: &[(&str, &str)]) -> Vec<Header> {
    pairs
        .iter()
        .filter_map(|(name, value)| Header::from_bytes(name.as_bytes(), value.as_bytes()).ok())
        .collect()
}

/// Counts one file being sent, until dropped.
struct FileSend;

impl FileSend {
    fn begin() -> Option<Self> {
        let count = FILE_SENDS.fetch_add(1, Ordering::Relaxed);
        if count >= MAX_FILE_SENDS {
            FILE_SENDS.fetch_sub(1, Ordering::Relaxed);
            return None;
        }
        Some(Self)
    }
}

impl Drop for FileSend {
    fn drop(&mut self) {
        FILE_SENDS.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Sends a part of a file on a thread of its own: the browser takes it as it
/// plays, which can last as long as the film, and must not hold up a worker.
/// `limited`: it leaves this computer, so the user's limit holds.
pub(crate) fn send_file(
    request: tiny_http::Request,
    status: u16,
    content_type: &str,
    part: FilePart,
    limited: bool,
) {
    let range = if status == 206 {
        format!(
            "bytes {}-{}/{}",
            part.start,
            part.start + part.length.saturating_sub(1),
            part.total
        )
    } else {
        format!("bytes */{}", part.total)
    };
    let mut pairs = vec![
        ("Content-Type", content_type),
        ("Accept-Ranges", "bytes"),
        (
            "Cache-Control",
            if part.keep {
                "private, max-age=86400"
            } else {
                "no-store"
            },
        ),
    ];
    if status != 200 {
        pairs.push(("Content-Range", range.as_str()));
    }
    let headers = headers(&pairs);
    let Some(sending) = FileSend::begin() else {
        let _ = request.respond(Response::empty(StatusCode(503)));
        return;
    };
    let Ok(length) = usize::try_from(part.length) else {
        let _ = request.respond(Response::empty(StatusCode(500)));
        return;
    };
    let content = part.content.read_from(part.start).take(part.length);
    let content: Box<dyn Read + Send> = if limited {
        Box::new(Throttled(content))
    } else {
        Box::new(content)
    };
    let response = Response::new(StatusCode(status), headers, content, Some(length), None)
        // Always with its length: a browser wants to know how much is coming.
        .with_chunked_threshold(usize::MAX);
    let sent = thread::Builder::new()
        .name("remote-file".to_string())
        .spawn(move || {
            let _sending = sending;
            let _ = request.respond(response);
        });
    // If no thread can be started the request is dropped, which closes the connection.
    drop(sent);
}

struct Running {
    /// Takes the connections and holds the port.
    front: Front,
    server: Arc<Server>,
    stop: Arc<AtomicBool>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteInfo {
    pub enabled: bool,
    /// The address the server listens on; `0.0.0.0` stands for all.
    pub address: String,
    pub port: u16,
    pub https: bool,
    /// Whether name and password are asked for.
    pub login: bool,
    /// The user name set, also while the login is off.
    pub user: String,
    /// Whether a password is set.
    pub has_password: bool,
    /// The user's own certificate for HTTPS; without one the app issues its own.
    pub certificate_file: Option<String>,
    /// The key to it, if it has a file of its own.
    pub key_file: Option<String>,
    /// This machine's addresses in its networks, to choose from.
    pub addresses: Vec<String>,
    /// Addresses under which other devices reach the remote control.
    pub urls: Vec<String>,
    pub error: Option<String>,
}

/// This machine's address in the local network. No packet is sent: connecting a
/// UDP socket only makes the system pick the outgoing interface.
fn lan_address() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    let address = socket.local_addr().ok()?.ip();
    (!address.is_loopback() && !address.is_unspecified()).then_some(address)
}

/// This machine's IPv4 addresses in its networks, without the loopback one.
fn local_addresses() -> Vec<String> {
    let mut addresses: Vec<Ipv4Addr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|interface| match interface.ip() {
            IpAddr::V4(address) if !address.is_loopback() => Some(address),
            _ => None,
        })
        .collect();
    addresses.sort();
    addresses.dedup();
    addresses.iter().map(Ipv4Addr::to_string).collect()
}

/// Opens the port. A server that was just switched off releases it a moment
/// later, hence the retries.
fn bind(address: SocketAddr) -> std::io::Result<TcpListener> {
    let mut attempts = 0;
    loop {
        match TcpListener::bind(address) {
            Ok(listener) => return Ok(listener),
            Err(error) if attempts >= 20 => return Err(error),
            Err(_) => {
                attempts += 1;
                thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

/// Starts the server, on this machine only, and the front that takes the
/// connections from outside, with HTTPS or without.
fn open(
    endpoint: Endpoint,
    certificate_dir: &Path,
    certificate: &Source,
) -> Result<(Server, Front), Box<dyn std::error::Error + Send + Sync>> {
    let listener = bind(endpoint.socket())?;
    let mut names = local_addresses();
    if !endpoint.address.is_unspecified() {
        names.push(endpoint.address.to_string());
    }
    let identity = match Identity::of(certificate, certificate_dir, &names) {
        Ok(identity) => Some(identity),
        Err(error) if endpoint.https => return Err(error),
        // Only needed to send browsers back from an old `https` address.
        Err(_) => None,
    };
    let inner = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let inner_address = inner.local_addr()?;
    let server = Server::from_listener(inner, None)?;
    let front = Front::start(listener, inner_address, identity.as_ref(), endpoint.https)?;
    Ok((server, front))
}

/// The remote control server, switched on and off at runtime.
pub struct Remote {
    player: Arc<Player>,
    assets: Assets,
    endpoint: Mutex<Endpoint>,
    gate: Arc<Mutex<Gate>>,
    /// Where the app's own certificate is kept.
    certificate_dir: PathBuf,
    /// Whose certificate HTTPS uses.
    certificate: Mutex<Source>,
    running: Mutex<Option<Running>>,
    error: Mutex<Option<String>>,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Remote {
    pub fn new(player: Arc<Player>, assets: Assets, endpoint: Endpoint, login: Login) -> Self {
        Self {
            player,
            assets,
            endpoint: Mutex::new(endpoint),
            gate: Arc::new(Mutex::new(Gate::new(login))),
            certificate_dir: std::env::temp_dir(),
            certificate: Mutex::new(Source::Generated),
            running: Mutex::new(None),
            error: Mutex::new(None),
        }
    }

    pub fn set_certificate_dir(&mut self, dir: PathBuf) {
        self.certificate_dir = dir;
    }

    /// The user's own certificate for HTTPS, at the start of the app.
    pub fn use_certificate(&mut self, source: Source) {
        self.certificate = Mutex::new(source);
    }

    fn start(&self, endpoint: Endpoint) -> Result<Running, String> {
        let certificate = lock(&self.certificate).clone();
        let language = self.player.language();
        let (server, front) =
            open(endpoint, &self.certificate_dir, &certificate).map_err(|error| {
                // A message of the app's own comes in the user's language.
                let why = error
                    .downcast_ref::<FileError>()
                    .map_or_else(|| error.to_string(), |file| file.message(language));
                match language {
                    Lang::De => format!(
                        "Die Fernbedienung konnte unter {} nicht gestartet werden: {why}",
                        endpoint.socket()
                    ),
                    Lang::En => format!(
                        "The remote control could not be started at {}: {why}",
                        endpoint.socket()
                    ),
                }
            })?;
        let server = Arc::new(server);
        let stop = Arc::new(AtomicBool::new(false));
        for i in 0..WORKERS {
            let (server, stop) = (Arc::clone(&server), Arc::clone(&stop));
            let (player, assets) = (Arc::clone(&self.player), Arc::clone(&self.assets));
            let gate = Arc::clone(&self.gate);
            thread::Builder::new()
                .name(format!("remote-{i}"))
                .spawn(move || serve(&server, &stop, &player, &assets, &gate))
                .map_err(|error| error.to_string())?;
        }
        log::info(
            "remote",
            format!(
                "listening at {}, https: {}",
                endpoint.socket(),
                endpoint.https
            ),
        );
        Ok(Running {
            front,
            server,
            stop,
        })
    }

    fn stop(running: &mut Option<Running>) {
        if let Some(old) = running.take() {
            // First: it frees the port and ends every connection.
            drop(old.front);
            // The workers end by themselves. They are not waited for, because
            // one may be loading a stream for a browser, which takes a while.
            old.stop.store(true, Ordering::Relaxed);
            old.server.unblock();
        }
    }

    pub fn set_enabled(&self, enabled: bool) -> RemoteInfo {
        {
            let mut running = lock(&self.running);
            let mut error = lock(&self.error);
            *error = None;
            if !enabled {
                Self::stop(&mut running);
            } else if running.is_none() {
                let endpoint = *lock(&self.endpoint);
                match self.start(endpoint) {
                    Ok(started) => *running = Some(started),
                    Err(message) => *error = Some(message),
                }
            }
        }
        self.info()
    }

    /// Moves the remote control to another address or port. If it is on and
    /// cannot listen there, it stays where it was and says why.
    pub fn set_endpoint(&self, next: Endpoint) -> RemoteInfo {
        {
            let mut running = lock(&self.running);
            let mut error = lock(&self.error);
            let mut endpoint = lock(&self.endpoint);
            *error = None;
            let previous = *endpoint;
            if next != previous && running.is_some() {
                Self::stop(&mut running);
                match self.start(next) {
                    Ok(started) => {
                        *running = Some(started);
                        *endpoint = next;
                    }
                    Err(message) => {
                        let stays = match self.player.language() {
                            Lang::De => format!("Es bleibt bei {}.", previous.socket()),
                            Lang::En => format!("It stays at {}.", previous.socket()),
                        };
                        *error = Some(format!("{message} {stays}"));
                        *running = self.start(previous).ok();
                    }
                }
            } else {
                // Switched off, the choice is only kept for later.
                *endpoint = next;
            }
        }
        self.info()
    }

    /// Switches the encryption on or off; the address and port stay.
    pub fn set_https(&self, https: bool) -> RemoteInfo {
        let endpoint = *lock(&self.endpoint);
        self.set_endpoint(endpoint.with_https(https))
    }

    /// Chooses whose certificate HTTPS uses. Files that cannot be used are
    /// refused and the choice stays as it was.
    pub fn set_certificate(&self, next: Source) -> RemoteInfo {
        {
            let mut running = lock(&self.running);
            let mut error = lock(&self.error);
            *error = None;
            let language = self.player.language();
            let checked = match &next {
                Source::Generated => Ok(()),
                Source::Files { certificate, key } => {
                    Identity::from_files(certificate, key.as_deref()).map(drop)
                }
            };
            match checked {
                Err(refused) => *error = Some(refused.message(language)),
                Ok(()) => {
                    let endpoint = *lock(&self.endpoint);
                    let previous = std::mem::replace(&mut *lock(&self.certificate), next);
                    if running.is_some() && endpoint.https {
                        Self::stop(&mut running);
                        match self.start(endpoint) {
                            Ok(started) => *running = Some(started),
                            Err(message) => {
                                *lock(&self.certificate) = previous;
                                *error = Some(message);
                                *running = self.start(endpoint).ok();
                            }
                        }
                    }
                }
            }
        }
        self.info()
    }

    pub fn login(&self) -> Login {
        lock(&self.gate).login().clone()
    }

    /// Applies at once, also to browsers that are connected already.
    pub fn set_login(&self, login: Login) -> RemoteInfo {
        *lock(&self.gate) = Gate::new(login);
        self.info()
    }

    pub fn info(&self) -> RemoteInfo {
        let login = self.login();
        let enabled = lock(&self.running).is_some();
        let endpoint = *lock(&self.endpoint);
        let (certificate_file, key_file) = match &*lock(&self.certificate) {
            Source::Generated => (None, None),
            Source::Files { certificate, key } => (
                Some(certificate.display().to_string()),
                key.as_ref().map(|key| key.display().to_string()),
            ),
        };
        RemoteInfo {
            certificate_file,
            key_file,
            enabled,
            address: endpoint.address.to_string(),
            port: endpoint.port,
            https: endpoint.https,
            login: login.enabled,
            has_password: login.is_set(),
            user: login.user,
            addresses: local_addresses(),
            urls: if enabled {
                endpoint.url().into_iter().collect()
            } else {
                Vec::new()
            },
            error: lock(&self.error).clone(),
        }
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        self.set_enabled(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::MpvOptions;

    fn player() -> Player {
        // No mpv is started by the routes these tests call.
        let player = Player::new(MpvOptions {
            binary: "mpv-das-es-nicht-gibt".into(),
            extra_args: Vec::new(),
            video_window: None,
            ytdl: None,
        })
        .unwrap();
        // Two outputs, for what concerns more than the main one.
        player.add_slot(false).unwrap();
        player
    }

    fn assets() -> Assets {
        Arc::new(|path: &str| match path {
            "index.html" => Some((b"<html>".to_vec(), "text/html".to_string())),
            "assets/app one.js" => Some((b"js".to_vec(), "text/javascript".to_string())),
            _ => None,
        })
    }

    fn call(player: &Player, method: &str, url: &str, body: &str) -> (u16, Value) {
        let request = ApiRequest {
            method,
            url,
            body,
            origin: None,
            host: Some("192.168.1.5:7420"),
            range: None,
        };
        let response = handle(player, &assets(), &request);
        let value = serde_json::from_slice(&response.body).unwrap_or(Value::Null);
        (response.status, value)
    }

    /// Sends raw text and gives back everything that is answered.
    fn talk(stream: &mut (impl Read + std::io::Write), request: &str) -> String {
        stream.write_all(request.as_bytes()).unwrap();
        let mut answer = Vec::new();
        let _ = stream.read_to_end(&mut answer);
        String::from_utf8_lossy(&answer).into_owned()
    }

    /// A free port of this machine alone.
    fn endpoint() -> Endpoint {
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        Endpoint::parse("127.0.0.1", port.into()).unwrap()
    }

    const ASK: &str = "GET /api/clock HTTP/1.1\r\nHost: x\r\nConnection: close\r\n";

    #[test]
    fn a_login_guards_everything_and_applies_at_once() {
        let endpoint = endpoint();
        let remote = Remote::new(Arc::new(player()), assets(), endpoint, Login::default());
        assert!(remote.set_enabled(true).enabled);
        let ask = |extra: &str| {
            let mut stream = std::net::TcpStream::connect(endpoint.socket()).unwrap();
            talk(&mut stream, &format!("{ASK}{extra}\r\n"))
        };
        assert!(ask("").starts_with("HTTP/1.1 200"));
        let info = remote.set_login(Login::new("a", "b").unwrap());
        assert!(info.login && info.has_password);
        let refused = ask("");
        assert!(refused.starts_with("HTTP/1.1 401"), "{refused}");
        assert!(refused.contains("WWW-Authenticate: Basic"));
        // `a:b` and `a:c` in base64; the first twice, as the second time takes the short way.
        assert!(ask("Authorization: Basic YTpi\r\n").starts_with("HTTP/1.1 200"));
        assert!(ask("Authorization: Basic YTpi\r\n").starts_with("HTTP/1.1 200"));
        assert!(ask("Authorization: Basic YTpj\r\n").starts_with("HTTP/1.1 401"));
        remote.set_login(Login::new("a", "neu").unwrap());
        assert!(ask("Authorization: Basic YTpi\r\n").starts_with("HTTP/1.1 401"));
    }

    #[test]
    fn browsers_only_steer_if_the_computer_allows_it() {
        let player = player();
        let ask = |method, path| call(&player, method, path, r#"{"volume":40}"#).0;
        assert_eq!(ask("PUT", "/api/volume"), 200);
        player.set_allow_control(false).unwrap();
        assert_eq!(ask("PUT", "/api/volume"), 403);
        assert_eq!(ask("DELETE", "/api/download"), 403);
        // Watching goes on.
        assert_eq!(ask("GET", "/api/state"), 200);
    }

    #[test]
    fn a_browser_sends_a_file_only_if_that_is_allowed() {
        let dir =
            std::env::temp_dir().join(format!("audio-sync-route-sent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let player = Arc::new(player());
        player.set_upload_dir(dir.clone()).unwrap();
        let endpoint = endpoint();
        let mut remote = Remote::new(Arc::clone(&player), assets(), endpoint, Login::default());
        remote.set_certificate_dir(dir.join("certificate"));
        remote.set_enabled(true);
        // Far more than any other body may have.
        let sound = "x".repeat(3 * MAX_BODY_BYTES as usize);
        let send = |more: &str| {
            let mut stream = std::net::TcpStream::connect(endpoint.socket()).unwrap();
            let ask = format!(
                "POST /api/pool/upload?name=Ton%201.mp3 HTTP/1.1\r\nHost: x\r\n{more}Content-Length: {}\r\nConnection: close\r\n\r\n{sound}",
                sound.len()
            );
            talk(&mut stream, &ask)
        };
        assert!(send("").starts_with("HTTP/1.1 403"));
        player.set_allow_upload(true).unwrap();
        assert!(send("Origin: http://elsewhere\r\n").starts_with("HTTP/1.1 403"));
        assert!(!dir.join("Ton 1.mp3").exists());
        let answer = send("Origin: http://x\r\n");
        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
        assert_eq!(
            std::fs::metadata(dir.join("Ton 1.mp3")).unwrap().len(),
            sound.len() as u64
        );
        assert_eq!(player.state().pool[0].file_name, "Ton 1.mp3");
        // Turned away by its size alone, before any of it is taken.
        player.set_max_upload(1).unwrap();
        let mut stream = std::net::TcpStream::connect(endpoint.socket()).unwrap();
        std::io::Write::write_all(&mut stream, b"POST /api/pool/upload?name=b.mp3 HTTP/1.1\r\nHost: x\r\nOrigin: http://x\r\nContent-Length: 1000000001\r\n\r\n")
            .unwrap();
        let mut status = [0; 12];
        stream.read_exact(&mut status).unwrap();
        assert_eq!(&status, b"HTTP/1.1 413");
        assert!(!dir.join("b.mp3").exists());
        drop(stream);
        remote.set_enabled(false);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_pool_answers_with_clear_errors() {
        let player = player();
        let ask = |method, path, body| call(&player, method, path, body).0;
        assert_eq!(ask("POST", "/api/pool", "{}"), 400);
        assert_eq!(ask("POST", "/api/pool", r#"{"sources":["av://x"]}"#), 422);
        assert_eq!(ask("DELETE", "/api/pool/5", ""), 404);
        assert_eq!(ask("PATCH", "/api/pool/5", r#"{"start":1}"#), 404);
        assert_eq!(ask("PUT", "/api/pool/5/gain", r#"{"gain":3}"#), 404);
        assert_eq!(ask("PUT", "/api/pool/5/gain", "{}"), 400);
        assert_eq!(ask("POST", "/api/pool/5/retry", ""), 404);
        assert_eq!(ask("GET", "/api/pool/5/waveform", ""), 404);
        // Nothing is queued: nothing happens.
        assert_eq!(ask("POST", "/api/next", ""), 200);
        assert_eq!(ask("PUT", "/api/queue", "{}"), 400);
        assert_eq!(ask("POST", "/api/playlist", "{}"), 400);
        assert_eq!(ask("POST", "/api/playlist", r#"{"address":"av://x"}"#), 422);
        assert_eq!(ask("PUT", "/api/queue", r#"{"items":[5]}"#), 404);
        assert_eq!(ask("PUT", "/api/queue", r#"{"items":[]}"#), 200);
        assert_eq!(ask("PUT", "/api/slots/0/pool", r#"{"item":5}"#), 404);
        assert_eq!(ask("PUT", "/api/slots/0/pool", r#"{"track":1}"#), 400);
    }

    #[test]
    fn switching_https_ends_old_connections_and_does_not_wait_for_them() {
        let dir =
            std::env::temp_dir().join(format!("audio-sync-route-switch-{}", std::process::id()));
        let endpoint = endpoint();
        let mut remote = Remote::new(Arc::new(player()), assets(), endpoint, Login::default());
        remote.set_certificate_dir(dir.clone());
        remote.set_enabled(true);
        // A browser keeps its connection and asks over it again and again.
        let mut old = std::net::TcpStream::connect(endpoint.socket()).unwrap();
        old.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let ask = b"GET /api/clock HTTP/1.1\r\nHost: x\r\n\r\n";
        let mut buffer = [0; 4096];
        std::io::Write::write_all(&mut old, ask).unwrap();
        assert!(old.read(&mut buffer).unwrap() > 0);

        let started = std::time::Instant::now();
        assert!(remote.set_https(true).https);
        assert!(started.elapsed() < Duration::from_secs(2));
        // It must notice at once that this server is gone, not wait forever.
        let _ = std::io::Write::write_all(&mut old, ask);
        let ended = match old.read(&mut buffer) {
            Ok(count) => count == 0,
            Err(error) => error.kind() == std::io::ErrorKind::ConnectionReset,
        };
        assert!(ended, "the old connection hangs");
        remote.set_enabled(false);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn https_can_be_switched_on_and_off_while_running() {
        use tokio_rustls::rustls::pki_types::pem::PemObject;
        use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName};
        use tokio_rustls::rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};

        let dir =
            std::env::temp_dir().join(format!("audio-sync-route-https-{}", std::process::id()));
        let endpoint = endpoint();
        let mut remote = Remote::new(Arc::new(player()), assets(), endpoint, Login::default());
        remote.set_certificate_dir(dir.clone());
        remote.set_enabled(true);
        let info = remote.set_https(true);
        assert!(info.enabled && info.https, "{info:?}");
        assert!(info.urls[0].starts_with("https://127.0.0.1:"));

        let kept: Value =
            serde_json::from_slice(&std::fs::read(dir.join("remote-certificate.json")).unwrap())
                .unwrap();
        let certificate =
            CertificateDer::from_pem_slice(kept["certificate"].as_str().unwrap().as_bytes())
                .unwrap();
        let mut trusted = RootCertStore::empty();
        trusted.add(certificate).unwrap();
        let config = ClientConfig::builder_with_provider(Arc::new(crate::tls::provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(trusted)
            .with_no_client_auth();
        let config = Arc::new(config);
        let client = ClientConnection::new(
            Arc::clone(&config),
            ServerName::try_from("127.0.0.1").unwrap(),
        )
        .unwrap();
        let stream = std::net::TcpStream::connect(endpoint.socket()).unwrap();
        let answer = talk(&mut StreamOwned::new(client, stream), &format!("{ASK}\r\n"));
        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");

        // Without encryption the browser is only told where to go.
        let mut plain = std::net::TcpStream::connect(endpoint.socket()).unwrap();
        let answer = talk(&mut plain, &format!("{ASK}\r\n"));
        assert!(answer.contains("Location: https://x/api/clock"), "{answer}");

        let client = ClientConnection::new(
            Arc::clone(&config),
            ServerName::try_from("127.0.0.1").unwrap(),
        );
        assert!(!remote.set_https(false).https);
        // A page opened with HTTPS is told where the app is now.
        let stream = std::net::TcpStream::connect(endpoint.socket()).unwrap();
        let answer = talk(
            &mut StreamOwned::new(client.unwrap(), stream),
            &format!("{ASK}\r\n"),
        );
        assert!(answer.contains("Location: http://x/api/clock"), "{answer}");
        let mut plain = std::net::TcpStream::connect(endpoint.socket()).unwrap();
        assert!(talk(&mut plain, &format!("{ASK}\r\n")).starts_with("HTTP/1.1 200"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn https_takes_a_certificate_from_the_users_files() {
        use rcgen::{CertificateParams, KeyPair};

        let dir =
            std::env::temp_dir().join(format!("audio-sync-route-ownfiles-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let key = KeyPair::generate().unwrap();
        let certificate = CertificateParams::new(vec!["127.0.0.1".to_string()])
            .unwrap()
            .self_signed(&key)
            .unwrap();
        let (certificate_file, key_file) = (dir.join("own.crt"), dir.join("own.key"));
        std::fs::write(&certificate_file, certificate.pem()).unwrap();
        std::fs::write(&key_file, key.serialize_pem()).unwrap();
        let both_file = dir.join("both.pem");
        std::fs::write(&both_file, certificate.pem() + &key.serialize_pem()).unwrap();
        let other_key = dir.join("other.key");
        std::fs::write(&other_key, KeyPair::generate().unwrap().serialize_pem()).unwrap();

        let endpoint = endpoint().with_https(true);
        let mut remote = Remote::new(Arc::new(player()), assets(), endpoint, Login::default());
        remote.set_certificate_dir(dir.clone());
        remote.set_enabled(true);
        let files = |certificate: &Path, key: Option<&Path>| Source::Files {
            certificate: certificate.to_path_buf(),
            key: key.map(Path::to_path_buf),
        };

        let info = remote.set_certificate(files(&certificate_file, Some(&key_file)));
        assert!(info.enabled && info.error.is_none(), "{info:?}");
        assert_eq!(
            info.certificate_file,
            Some(certificate_file.display().to_string())
        );
        let served = served_certificate(endpoint.socket());
        assert_eq!(served.as_slice(), certificate.der().as_ref());

        // One file with both in it.
        let info = remote.set_certificate(files(&both_file, None));
        assert!(info.enabled && info.error.is_none(), "{info:?}");
        assert_eq!(info.key_file, None);

        // What cannot be used is refused, and the old choice stays.
        for (certificate, key) in [
            (certificate_file.as_path(), Some(other_key.as_path())),
            (key_file.as_path(), Some(key_file.as_path())),
            (certificate_file.as_path(), None),
            (dir.join("missing.crt").as_path(), None),
        ] {
            let info = remote.set_certificate(files(certificate, key));
            assert!(info.error.is_some(), "{certificate:?} {key:?}");
            assert!(info.enabled, "{info:?}");
            assert_eq!(info.certificate_file, Some(both_file.display().to_string()));
        }

        let info = remote.set_certificate(Source::Generated);
        assert!(info.enabled && info.certificate_file.is_none(), "{info:?}");
        assert_ne!(
            served_certificate(endpoint.socket()).as_slice(),
            certificate.der().as_ref()
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The certificate the server at `address` shows, whoever issued it.
    fn served_certificate(address: std::net::SocketAddr) -> Vec<u8> {
        use tokio_rustls::rustls::client::danger::{
            HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier,
        };
        use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName, UnixTime};
        use tokio_rustls::rustls::{
            ClientConfig, ClientConnection, DigitallySignedStruct, Error, SignatureScheme,
            StreamOwned,
        };

        #[derive(Debug)]
        struct Anyone;
        impl ServerCertVerifier for Anyone {
            fn verify_server_cert(
                &self,
                _: &CertificateDer<'_>,
                _: &[CertificateDer<'_>],
                _: &ServerName<'_>,
                _: &[u8],
                _: UnixTime,
            ) -> Result<ServerCertVerified, Error> {
                Ok(ServerCertVerified::assertion())
            }
            fn verify_tls12_signature(
                &self,
                _: &[u8],
                _: &CertificateDer<'_>,
                _: &DigitallySignedStruct,
            ) -> Result<HandshakeSignatureValid, Error> {
                Ok(HandshakeSignatureValid::assertion())
            }
            fn verify_tls13_signature(
                &self,
                _: &[u8],
                _: &CertificateDer<'_>,
                _: &DigitallySignedStruct,
            ) -> Result<HandshakeSignatureValid, Error> {
                Ok(HandshakeSignatureValid::assertion())
            }
            fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
                crate::tls::provider()
                    .signature_verification_algorithms
                    .supported_schemes()
            }
        }

        let config = ClientConfig::builder_with_provider(Arc::new(crate::tls::provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(Anyone))
            .with_no_client_auth();
        let client =
            ClientConnection::new(Arc::new(config), ServerName::try_from("127.0.0.1").unwrap())
                .unwrap();
        let stream = std::net::TcpStream::connect(address).unwrap();
        let mut stream = StreamOwned::new(client, stream);
        let answer = talk(&mut stream, &format!("{ASK}\r\n"));
        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
        stream.conn.peer_certificates().unwrap()[0].to_vec()
    }

    #[test]
    fn state_is_served_in_camel_case() {
        let (status, state) = call(&player(), "GET", "/api/state", "");
        assert_eq!(status, 200);
        assert_eq!(state["playing"], false);
        assert_eq!(state["slots"].as_array().map(Vec::len), Some(2));
        assert_eq!(state["slots"][1]["offsetMs"], 0.0);
        assert!(state["slots"][1]["driftMs"].is_null());
        assert_eq!(state["slots"][0]["device"], "auto");
        assert_eq!(state["slots"][1]["device"], "none");
        assert!(state["slots"][0]["fileName"].is_null());
    }

    #[test]
    fn the_language_is_switched_and_errors_follow_it() {
        let player = player();
        let (_, state) = call(&player, "GET", "/api/state", "");
        assert_eq!(state["language"], "de");
        let (status, error) = call(&player, "GET", "/api/nichts", "");
        assert_eq!(
            (status, &error["error"]),
            (404, &json!("Diese Adresse gibt es nicht."))
        );

        let (status, state) = call(&player, "PUT", "/api/language", r#"{"language":"en"}"#);
        assert_eq!((status, &state["language"]), (200, &json!("en")));
        let (status, error) = call(&player, "GET", "/api/nichts", "");
        assert_eq!(
            (status, &error["error"]),
            (404, &json!("There is no such address."))
        );
        let (status, error) = call(&player, "PATCH", "/api/slots/0", r#"{"offsetMs":5}"#);
        assert_eq!(
            (status, &error["error"]),
            (
                422,
                &json!("The main track sets the clock and has no offset.")
            )
        );
        let (status, error) = call(&player, "PUT", "/api/language", r#"{"language":"fr"}"#);
        assert_eq!(
            (status, &error["error"]),
            (
                400,
                &json!("The field “language” is missing or has the wrong type.")
            )
        );
        assert_eq!(call(&player, "PUT", "/api/language", "{}").0, 400);
        assert_eq!(call(&player, "GET", "/api/state", "").1["language"], "en");
    }

    #[test]
    fn a_range_header_is_read_as_the_standard_says() {
        assert_eq!(wanted(None, 1000), Wanted::Whole);
        assert_eq!(wanted(Some("bytes=0-"), 1000), Wanted::Part(0, 999));
        assert_eq!(wanted(Some("bytes=200-299"), 1000), Wanted::Part(200, 299));
        // Past the end, the end is the last byte there is.
        assert_eq!(wanted(Some("bytes=900-5000"), 1000), Wanted::Part(900, 999));
        assert_eq!(wanted(Some(" bytes=0-1 "), 1000), Wanted::Part(0, 1));
        // The last 100 bytes; more than there are gives all.
        assert_eq!(wanted(Some("bytes=-100"), 1000), Wanted::Part(900, 999));
        assert_eq!(wanted(Some("bytes=-5000"), 1000), Wanted::Part(0, 999));
        // Nothing of the file lies there.
        assert_eq!(wanted(Some("bytes=1000-"), 1000), Wanted::Nothing);
        assert_eq!(wanted(Some("bytes=-0"), 1000), Wanted::Nothing);
        assert_eq!(wanted(Some("bytes=0-"), 0), Wanted::Nothing);
        // What is not understood is answered with the whole file.
        assert_eq!(wanted(Some("bytes=0-1,5-9"), 1000), Wanted::Whole);
        assert_eq!(wanted(Some("items=0-1"), 1000), Wanted::Whole);
        assert_eq!(wanted(Some("bytes=5-2"), 1000), Wanted::Whole);
        assert_eq!(wanted(Some("bytes=a-b"), 1000), Wanted::Whole);
        assert_eq!(wanted(Some("bytes=-"), 1000), Wanted::Whole);
    }

    #[test]
    fn listening_is_off_until_allowed_at_the_computer() {
        let player = player();
        let (_, state) = call(&player, "GET", "/api/state", "");
        assert_eq!(state["allowListening"], false);
        // Not allowed, and nothing loaded: there is nothing to listen to.
        let (status, sound) = call(&player, "GET", "/api/slots/0/listen", "");
        assert_eq!((status, &sound), (200, &json!({ "status": "none" })));
        assert_eq!(call(&player, "GET", "/api/slots/9/listen", "").0, 404);
        assert_eq!(
            call(&player, "GET", "/api/listen/0123456789abcdef.wav", "").0,
            404
        );
        // The remote control cannot allow it itself.
        assert_eq!(
            call(&player, "PUT", "/api/listening", r#"{"allow":true}"#).0,
            404
        );
        assert_eq!(
            call(&player, "GET", "/api/state", "").1["allowListening"],
            false
        );
        // Allowed, a name that is none of ours still finds nothing.
        player.set_allow_listening(true).unwrap();
        assert_eq!(
            call(&player, "GET", "/api/state", "").1["allowListening"],
            true
        );
        for name in [
            "0123456789abcdef.wav",
            "..%2Fsettings.json",
            "x.wav",
            "0123456789abcdef.wav.part",
        ] {
            let url = format!("/api/listen/{name}");
            assert_eq!(call(&player, "GET", &url, "").0, 404, "{name}");
        }
    }

    #[test]
    fn the_clock_stands_while_nothing_plays() {
        let player = player();
        let (status, clock) = call(&player, "GET", "/api/clock", "");
        assert_eq!(
            (status, &clock),
            (
                200,
                &json!({ "playing": false, "position": 0.0, "speed": 1.0 })
            )
        );
    }

    #[test]
    fn a_reset_brings_back_the_first_output() {
        let player = player();
        call(&player, "POST", "/api/slots", r#"{"copy":false}"#);
        call(
            &player,
            "PATCH",
            "/api/slots/0",
            r#"{"volume":20,"name":"Kitchen"}"#,
        );
        call(&player, "PUT", "/api/volume", r#"{"volume":30}"#);
        let (status, state) = call(&player, "POST", "/api/reset", "");
        assert_eq!(status, 200);
        assert_eq!(state["slots"].as_array().map(Vec::len), Some(1));
        assert_eq!(state["slots"][0]["volume"], 60.0);
        assert_eq!(state["slots"][0]["name"], Value::Null);
        assert_eq!(state["volume"], 100.0);
    }

    #[test]
    fn a_further_picture_window_needs_a_film() {
        let player = player();
        assert_eq!(call(&player, "POST", "/api/pictures", "").0, 422);
        assert_eq!(call(&player, "DELETE", "/api/pictures/2", "").0, 422);
        assert_eq!(call(&player, "DELETE", "/api/pictures/x", "").0, 404);
    }

    #[test]
    fn there_is_no_picture_for_browsers_without_a_film() {
        let player = player();
        assert_eq!(call(&player, "GET", "/api/picture", "").0, 404);
        player.set_allow_picture(true).unwrap();
        assert_eq!(
            call(&player, "GET", "/api/picture/status", ""),
            (200, json!({ "status": "none" }))
        );
    }

    #[test]
    fn speed_and_quality_are_set_for_all() {
        let player = player();
        let ask = |path, body| call(&player, "PUT", path, body);
        assert_eq!(player.state().max_height, Some(1080));
        let (status, state) = ask("/api/speed", r#"{"speed":1.5}"#);
        assert_eq!((status, &state["speed"]), (200, &json!(1.5)));
        assert_eq!(ask("/api/speed", r#"{"speed":99}"#).1["speed"], 4.0);
        assert_eq!(ask("/api/speed", "{}").0, 400);
        let (status, state) = ask("/api/quality", r#"{"maxHeight":null}"#);
        assert_eq!((status, &state["maxHeight"]), (200, &Value::Null));
        let (_, state) = ask("/api/quality", r#"{"maxHeight":720}"#);
        assert_eq!(state["maxHeight"], 720);
        let (_, state) = ask("/api/quality", r#"{"maxSound":128}"#);
        assert_eq!(state["maxSound"], 128);
        assert_eq!(state["maxHeight"], 720);
        assert_eq!(ask("/api/quality", r#"{"maxSound":-1}"#).0, 400);
        assert_eq!(ask("/api/quality", "{}").0, 400);
        assert_eq!(ask("/api/quality", r#"{"maxHeight":"hd"}"#).0, 400);
        assert_eq!(player.reset().unwrap().speed, 1.0);
    }

    #[test]
    fn the_general_volume_leaves_the_outputs_their_own() {
        let player = player();
        call(&player, "PATCH", "/api/slots/1", r#"{"volume":50}"#);
        let (status, state) = call(&player, "PUT", "/api/volume", r#"{"volume":140}"#);
        assert_eq!((status, &state["volume"]), (200, &json!(100.0)));
        let (_, state) = call(&player, "PUT", "/api/volume", r#"{"volume":30}"#);
        assert_eq!(state["volume"], 30.0);
        assert_eq!(state["slots"][1]["volume"], 50.0);
        // Nothing is loaded that could be skipped in.
        assert_eq!(
            call(&player, "POST", "/api/skip", r#"{"seconds":10}"#).0,
            422
        );
    }

    #[test]
    fn a_linked_browser_is_counted_at_its_output_if_allowed() {
        let player = player();
        let linked = || player.pause().unwrap().slots[1].linked;
        call(&player, "GET", "/api/clock?slot=1&browser=abc", "");
        assert_eq!(linked(), 0);
        player.set_allow_listening(true).unwrap();
        call(&player, "GET", "/api/clock?slot=1&browser=abc", "");
        call(&player, "GET", "/api/clock?slot=1&browser=abc", "");
        call(&player, "GET", "/api/clock", "");
        assert_eq!(linked(), 1);
    }

    #[test]
    fn each_device_belongs_to_one_output() {
        let player = player();
        // The first output plays on the system's default.
        let (status, error) = call(&player, "PATCH", "/api/slots/1", r#"{"device":"auto"}"#);
        assert_eq!(status, 422);
        assert!(error["error"].as_str().unwrap().contains("Ausgabe 1"));
        call(&player, "POST", "/api/slots", "");
        call(&player, "PATCH", "/api/slots/1", r#"{"device":"alsa/x"}"#);
        assert_eq!(
            call(&player, "PATCH", "/api/slots/2", r#"{"device":"alsa/x"}"#).0,
            422
        );
        // Its own again, and none at all as often as wanted.
        assert_eq!(
            call(&player, "PATCH", "/api/slots/1", r#"{"device":"alsa/x"}"#).0,
            200
        );
        assert_eq!(
            call(&player, "PATCH", "/api/slots/2", r#"{"device":"none"}"#).0,
            200
        );
        // Heard in browsers only, an output leaves its device to the others.
        call(&player, "PATCH", "/api/slots/1", r#"{"remoteOnly":true}"#);
        assert_eq!(
            call(&player, "PATCH", "/api/slots/2", r#"{"device":"alsa/x"}"#).0,
            200
        );
        let (_, state) = call(&player, "PATCH", "/api/slots/1", r#"{"remoteOnly":false}"#);
        assert_eq!(state["slots"][1]["device"], "none");
        assert_eq!(state["slots"][2]["device"], "alsa/x");
    }

    #[test]
    fn remote_only_keeps_the_device_for_later() {
        let player = player();
        let path = "/api/slots/1";
        call(&player, "PATCH", path, r#"{"device":"pipewire/x"}"#);
        let (status, state) = call(&player, "PATCH", path, r#"{"remoteOnly":true}"#);
        assert_eq!(
            (status, &state["slots"][1]["remoteOnly"]),
            (200, &json!(true))
        );
        assert_eq!(state["slots"][1]["device"], "pipewire/x");
        assert_eq!(state["slots"][0]["remoteOnly"], false);
    }

    #[test]
    fn waveforms_are_off_until_switched_on() {
        let player = player();
        assert_eq!(
            call(&player, "GET", "/api/state", "").1["showWaveform"],
            false
        );
        let (status, state) = call(&player, "PUT", "/api/waveform", r#"{"show":true}"#);
        assert_eq!((status, &state["showWaveform"]), (200, &json!(true)));
        assert_eq!(
            call(&player, "PUT", "/api/waveform", r#"{"show":"ja"}"#).0,
            400
        );
        // Nothing is loaded, so there is no waveform to have.
        let (status, wave) = call(&player, "GET", "/api/slots/0/waveform", "");
        assert_eq!((status, &wave), (200, &json!({ "status": "none" })));
        assert_eq!(call(&player, "GET", "/api/slots/9/waveform", "").0, 404);
    }

    #[test]
    fn offset_and_slot_settings_are_changed() {
        let player = player();
        let (status, state) = call(&player, "PATCH", "/api/slots/1", r#"{"offsetMs":-120.5}"#);
        assert_eq!(
            (status, &state["slots"][1]["offsetMs"]),
            (200, &json!(-120.5))
        );
        // The main output, at first output 1, sets the clock.
        assert_eq!(
            call(&player, "PATCH", "/api/slots/0", r#"{"offsetMs":5}"#).0,
            422
        );
        let (status, state) = call(
            &player,
            "PATCH",
            "/api/slots/1",
            r#"{"volume":35,"muted":true,"device":"pipewire/x"}"#,
        );
        assert_eq!(status, 200);
        assert_eq!(state["slots"][1]["volume"], 35.0);
        assert_eq!(state["slots"][1]["muted"], true);
        assert_eq!(state["slots"][1]["device"], "pipewire/x");
        assert_eq!(state["slots"][0]["volume"], 60.0);
    }

    #[test]
    fn the_source_can_be_taken_off_every_output() {
        let player = player();
        // The main one too, and also when there is nothing on it.
        for slot in 0..2 {
            let (status, state) = call(&player, "DELETE", &format!("/api/slots/{slot}/file"), "");
            assert_eq!(status, 200);
            assert!(state["slots"][slot]["path"].is_null());
        }
        assert_eq!(call(&player, "DELETE", "/api/slots/9/file", "").0, 404);
    }

    #[test]
    fn outputs_are_added_and_removed() {
        let player = player();
        // The main one stays.
        assert_eq!(call(&player, "DELETE", "/api/slots/0", "").0, 422);
        let (status, state) = call(&player, "POST", "/api/slots", "");
        assert_eq!(
            (status, state["slots"].as_array().map(Vec::len)),
            (200, Some(3))
        );
        call(
            &player,
            "PATCH",
            "/api/slots/2",
            r#"{"offsetMs":40,"volume":10}"#,
        );
        // Removing the second output moves the third one up, settings included.
        let (status, state) = call(&player, "DELETE", "/api/slots/1", "");
        assert_eq!(
            (status, state["slots"].as_array().map(Vec::len)),
            (200, Some(2))
        );
        assert_eq!(state["slots"][1]["offsetMs"], 40.0);
        assert_eq!(state["slots"][1]["volume"], 10.0);
        call(&player, "POST", "/api/slots", "");
        // Outputs change places, settings included.
        call(&player, "PATCH", "/api/slots/2", r#"{"volume":70}"#);
        let (status, state) = call(&player, "POST", "/api/slots/2/move", r#"{"to":1}"#);
        assert_eq!(status, 200);
        assert_eq!(state["slots"][1]["volume"], 70.0);
        assert_eq!(state["slots"][2]["volume"], 10.0);
        assert_eq!(state["slots"][2]["offsetMs"], 40.0);
        // The main output moves like any other and stays the main one.
        assert_eq!(state["master"], 0);
        let (status, state) = call(&player, "POST", "/api/slots/0/move", r#"{"to":2}"#);
        assert_eq!((status, &state["master"]), (200, &json!(2)));
        assert_eq!(state["slots"][0]["volume"], 70.0);
        let (status, state) = call(&player, "POST", "/api/slots/2/move", r#"{"to":0}"#);
        assert_eq!((status, &state["master"]), (200, &json!(0)));
        // Another output becomes the main one; with nothing loaded nothing else changes.
        let (status, state) = call(&player, "PUT", "/api/master", r#"{"slot":1}"#);
        assert_eq!((status, &state["master"]), (200, &json!(1)));
        assert_eq!(call(&player, "DELETE", "/api/slots/1", "").0, 422);
        assert_eq!(call(&player, "PUT", "/api/master", r#"{"slot":9}"#).0, 404);
        assert_eq!(
            call(&player, "PUT", "/api/master", r#"{"slot":0.5}"#).0,
            400
        );
        let (_, state) = call(&player, "PUT", "/api/master", r#"{"slot":0}"#);
        assert_eq!(state["master"], 0);
        // Names: trimmed, and an empty one gives the number back.
        let (status, state) = call(
            &player,
            "PATCH",
            "/api/slots/1",
            r#"{"name":"  Kopfhörer   links "}"#,
        );
        assert_eq!(
            (status, &state["slots"][1]["name"]),
            (200, &json!("Kopfhörer links"))
        );
        let (_, state) = call(&player, "PATCH", "/api/slots/1", r#"{"name":" "}"#);
        assert_eq!(state["slots"][1]["name"], Value::Null);
        assert_eq!(
            call(&player, "POST", "/api/slots/1/move", r#"{"to":7}"#).0,
            404
        );
        assert_eq!(
            call(&player, "POST", "/api/slots/1/move", r#"{"to":1.5}"#).0,
            400
        );
        assert_eq!(call(&player, "DELETE", "/api/slots/0", "").0, 422);
        assert_eq!(call(&player, "DELETE", "/api/slots/9", "").0, 404);
        for _ in 0..5 {
            assert_eq!(call(&player, "POST", "/api/slots", "").0, 200);
        }
        let (status, body) = call(&player, "POST", "/api/slots", "");
        assert_eq!(status, 422);
        assert_eq!(body["error"], AppError::TooManySlots(8).to_string());
    }

    #[test]
    fn bad_input_gets_a_clear_error() {
        let player = player();
        let (status, body) = call(&player, "PATCH", "/api/slots/1", "kein json");
        assert_eq!(status, 400);
        assert!(body["error"].is_string());
        assert_eq!(
            call(&player, "PATCH", "/api/slots/1", r#"{"offsetMs":"viel"}"#).0,
            400
        );
        assert_eq!(
            call(&player, "PATCH", "/api/slots/7", r#"{"volume":1}"#).0,
            404
        );
        assert_eq!(call(&player, "PATCH", "/api/slots/7", "{}").0, 404);
        assert_eq!(call(&player, "GET", "/api/gibts-nicht", "").0, 404);
        assert_eq!(call(&player, "DELETE", "/api/state", "").0, 404);
    }

    #[test]
    fn player_errors_keep_their_message() {
        let player = player();
        let (status, body) = call(&player, "POST", "/api/play", "");
        assert_eq!(status, 422);
        assert_eq!(body["error"], AppError::NothingLoaded.to_string());
        let (status, body) = call(&player, "GET", "/api/devices", "");
        assert_eq!(status, 500);
        assert_eq!(body["error"], AppError::MpvNotFound.to_string());
    }

    #[test]
    fn only_files_and_network_streams_can_be_loaded() {
        let player = player();
        for source in ["av://lavfi:sine", "file:///etc/hostname", "edl://x"] {
            let body = json!({ "path": source }).to_string();
            let (status, body) = call(&player, "PUT", "/api/slots/0/file", &body);
            assert_eq!(status, 422, "{source}");
            assert!(body["error"].as_str().unwrap().contains("://"), "{body}");
        }
        let (status, _) = call(&player, "PUT", "/api/slots/0/file", r#"{"path":"  "}"#);
        assert_eq!(status, 422);
        // A stream address gets as far as mpv, which these tests do not have.
        let body = r#"{"path":"https://example.org/film.m3u8"}"#;
        let (status, body) = call(&player, "PUT", "/api/slots/0/file", body);
        assert_eq!(status, 500);
        assert_eq!(body["error"], AppError::MpvNotFound.to_string());
    }

    #[test]
    fn folders_are_listed_with_decoded_paths() {
        let dir =
            std::env::temp_dir().join(format!("audio-sync-route-http {}", std::process::id()));
        std::fs::create_dir_all(dir.join("Filme")).unwrap();
        let encoded = dir
            .display()
            .to_string()
            .replace('/', "%2F")
            .replace(' ', "+");
        let (status, listing) = call(&player(), "GET", &format!("/api/files?path={encoded}"), "");
        assert_eq!(status, 200);
        assert_eq!(listing["entries"][0]["name"], "Filme");
        assert_eq!(listing["entries"][0]["isDir"], true);
        assert_eq!(call(&player(), "GET", "/api/files", "").0, 200);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn foreign_sites_cannot_change_anything() {
        let player = player();
        let request = |origin: Option<&'static str>| ApiRequest {
            method: "PATCH",
            url: "/api/slots/1",
            body: r#"{"offsetMs":5}"#,
            origin,
            host: Some("192.168.1.5:7420"),
            range: None,
        };
        assert_eq!(
            handle(&player, &assets(), &request(Some("https://boese.example"))).status,
            403
        );
        assert_eq!(
            handle(
                &player,
                &assets(),
                &request(Some("http://192.168.1.5:7420"))
            )
            .status,
            200
        );
        assert_eq!(handle(&player, &assets(), &request(None)).status, 200);
    }

    #[test]
    fn ui_files_are_served() {
        let player = player();
        let get = |url: &str| {
            handle(
                &player,
                &assets(),
                &ApiRequest {
                    method: "GET",
                    url,
                    body: "",
                    origin: None,
                    host: None,
                    range: None,
                },
            )
        };
        let index = get("/");
        assert_eq!(
            (index.status, index.content_type.as_str()),
            (200, "text/html")
        );
        assert_eq!(get("/assets/app%20one.js").body, b"js");
        assert_eq!(get("/fehlt.css").status, 404);
    }

    #[test]
    fn percent_decoding() {
        assert_eq!(percent_decode("%2Fhome%2Fa+b"), "/home/a b");
        assert_eq!(percent_decode("K%C3%BCche"), "Küche");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz"), "%zz");
    }

    /// A browser opens several connections at once and keeps them. Each has to
    /// be answered while the others stay open.
    #[test]
    fn connections_that_come_at_once_are_all_answered() {
        use std::io::Write;
        for _ in 0..15 {
            // A port the system has free right now: a fixed one may still be
            // held from a run a moment ago.
            let port = std::net::TcpListener::bind(("127.0.0.1", 0))
                .and_then(|listener| listener.local_addr())
                .unwrap()
                .port();
            let remote = Remote::new(
                Arc::new(player()),
                assets(),
                Endpoint::parse("127.0.0.1", port.into()).unwrap(),
                Login::default(),
            );
            assert!(remote.set_enabled(true).error.is_none());
            let address = ("127.0.0.1", port);
            // Its threads are waiting for work.
            thread::sleep(Duration::from_millis(30));
            let start = std::sync::Barrier::new(12);
            let answered = thread::scope(|scope| {
                let all: Vec<_> = (0..12)
                    .map(|_| {
                        scope.spawn(|| {
                            let mut stream = std::net::TcpStream::connect(address).unwrap();
                            stream
                                .set_read_timeout(Some(Duration::from_secs(3)))
                                .unwrap();
                            start.wait();
                            stream
                                .write_all(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n")
                                .unwrap();
                            let answered = stream.read(&mut [0; 64]).is_ok();
                            // Kept open until all have tried.
                            start.wait();
                            answered
                        })
                    })
                    .collect();
                all.into_iter()
                    .map(|t| t.join().unwrap())
                    .filter(|ok| *ok)
                    .count()
            });
            assert_eq!(answered, 12, "on port {port}");
        }
    }

    #[test]
    fn server_answers_over_the_network_and_frees_the_port() {
        use std::io::Write;
        let port = 47_420;
        let endpoint = Endpoint {
            port,
            ..Endpoint::default()
        };
        let remote = Remote::new(Arc::new(player()), assets(), endpoint, Login::default());
        assert!(!remote.info().enabled);
        let info = remote.set_enabled(true);
        assert!(info.enabled, "{:?}", info.error);

        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .write_all(b"GET /api/state HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
        assert!(answer.contains("\"offsetMs\""));

        assert!(!remote.set_enabled(false).enabled);
        assert!(
            std::net::TcpStream::connect(("127.0.0.1", port)).is_err() || {
                // The listener closes a moment after the server is dropped.
                thread::sleep(Duration::from_millis(500));
                std::net::TcpStream::connect(("127.0.0.1", port)).is_err()
            }
        );
        // Switching it back on right away must work despite that delay.
        let again = remote.set_enabled(true);
        assert!(again.enabled, "{:?}", again.error);
    }

    #[test]
    fn address_and_port_are_checked() {
        assert_eq!(Endpoint::parse("", 7420).unwrap(), Endpoint::default());
        assert_eq!(
            Endpoint::parse(" 192.168.1.5 ", 8080).unwrap(),
            Endpoint {
                address: "192.168.1.5".parse().unwrap(),
                port: 8080,
                https: false,
            }
        );
        assert!(matches!(
            Endpoint::parse("mein-rechner", 7420),
            Err(AppError::BadAddress(_))
        ));
        for port in [0, 80, 1023, 65_536, 700_000] {
            assert!(matches!(
                Endpoint::parse("", port),
                Err(AppError::BadPort(_))
            ));
        }
        assert!(Endpoint::parse("", 1024).is_ok());
        assert!(Endpoint::parse("", 65_535).is_ok());
    }

    #[test]
    fn the_address_shown_fits_the_one_listened_on() {
        let local = Endpoint::parse("127.0.0.1", 7431).unwrap();
        assert_eq!(local.url().as_deref(), Some("http://127.0.0.1:7431/"));
        let v6 = Endpoint::parse("::1", 7431).unwrap();
        assert_eq!(v6.url().as_deref(), Some("http://[::1]:7431/"));
    }

    #[test]
    fn the_server_moves_to_another_address_and_port() {
        let can_connect = |port: u16| std::net::TcpStream::connect(("127.0.0.1", port)).is_ok();
        let first = Endpoint::parse("127.0.0.1", 47_431).unwrap();
        let remote = Remote::new(Arc::new(player()), assets(), first, Login::default());

        // Switched off, a new choice is only kept.
        let second = Endpoint::parse("127.0.0.1", 47_432).unwrap();
        let info = remote.set_endpoint(second);
        assert_eq!((info.enabled, info.port), (false, 47_432));
        assert!(!can_connect(47_432));

        assert!(remote.set_enabled(true).enabled);
        assert!(can_connect(47_432));

        // Switched on, it moves right away.
        let info = remote.set_endpoint(first);
        assert!(info.enabled, "{:?}", info.error);
        assert_eq!(info.urls, ["http://127.0.0.1:47431/"]);
        assert!(can_connect(47_431));

        // An address this machine does not have: it stays where it was and says so.
        let foreign = Endpoint::parse("203.0.113.7", 47_433).unwrap();
        let info = remote.set_endpoint(foreign);
        assert!(info.enabled);
        assert_eq!((info.address.as_str(), info.port), ("127.0.0.1", 47_431));
        assert!(info.error.is_some_and(|e| e.contains("203.0.113.7:47433")));
        assert!(can_connect(47_431));
    }
}
