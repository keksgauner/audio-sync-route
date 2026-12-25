//! REST interface and remote control for the local network. It serves the same
//! UI as the app window and maps each route onto a `Player` call.
//!
//! There is no login: whoever can reach the port can control playback and list
//! folders. It is therefore off until the user switches it on.

use std::io::Read;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde::Serialize;
use serde_json::{Value, json};
use tiny_http::{Header, Method, Response, Server};

use crate::error::AppError;
use crate::files;
use crate::lang::Lang;
use crate::player::Player;

pub const DEFAULT_PORT: u16 = 7420;
/// Lower ports need special rights on Linux.
pub const MIN_PORT: u16 = 1024;

/// Where the remote control listens: on one of this machine's addresses, or
/// on all of them, and on which port.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Endpoint {
    pub address: IpAddr,
    pub port: u16,
}

impl Default for Endpoint {
    fn default() -> Self {
        Self {
            address: Self::EVERY_ADDRESS,
            port: DEFAULT_PORT,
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
        Ok(Self { address, port })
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
        Some(format!("http://{}/", SocketAddr::new(host, self.port)))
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
}

#[derive(Debug)]
pub struct ApiResponse {
    pub status: u16,
    pub content_type: String,
    pub body: Vec<u8>,
}

enum ApiError {
    /// The body is not JSON.
    BadJson,
    /// A field of the body, by its name, is missing or of the wrong type.
    BadField(String),
    NotFound,
    Forbidden,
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
    match (request.method, segments) {
        ("GET", ["state"]) => to_json(player.state()),
        ("GET", ["devices"]) => to_json(player.devices()?),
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
        ApiError::App(error) => {
            let status = match error {
                AppError::MpvNotFound
                | AppError::Spawn(_)
                | AppError::Ipc(_)
                | AppError::Protocol(_)
                | AppError::Internal(_) => 500,
                AppError::BadSlot(_) => 404,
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

fn serve(server: &Server, stop: &AtomicBool, player: &Player, assets: &Assets) {
    while !stop.load(Ordering::Relaxed) {
        let mut request = match server.recv_timeout(Duration::from_millis(250)) {
            Ok(Some(request)) => request,
            Ok(None) => continue,
            Err(_) => break,
        };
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
        let (origin, host) = (header("Origin"), header("Host"));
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
            },
        );
        let mut response = Response::from_data(answer.body).with_status_code(answer.status);
        for (name, value) in [
            ("Content-Type", answer.content_type.as_str()),
            ("Cache-Control", "no-store"),
        ] {
            if let Ok(header) = Header::from_bytes(name.as_bytes(), value.as_bytes()) {
                response.add_header(header);
            }
        }
        let _ = request.respond(response);
    }
}

struct Running {
    server: Arc<Server>,
    stop: Arc<AtomicBool>,
    workers: Vec<JoinHandle<()>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteInfo {
    pub enabled: bool,
    /// The address the server listens on; `0.0.0.0` stands for all.
    pub address: String,
    pub port: u16,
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
fn bind(endpoint: Endpoint) -> Result<Server, Box<dyn std::error::Error + Send + Sync>> {
    let mut attempts = 0;
    loop {
        match Server::http(endpoint.socket()) {
            Ok(server) => return Ok(server),
            Err(error) if attempts >= 20 => return Err(error),
            Err(_) => {
                attempts += 1;
                thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

/// The remote control server, switched on and off at runtime.
pub struct Remote {
    player: Arc<Player>,
    assets: Assets,
    endpoint: Mutex<Endpoint>,
    running: Mutex<Option<Running>>,
    error: Mutex<Option<String>>,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Remote {
    pub fn new(player: Arc<Player>, assets: Assets, endpoint: Endpoint) -> Self {
        Self {
            player,
            assets,
            endpoint: Mutex::new(endpoint),
            running: Mutex::new(None),
            error: Mutex::new(None),
        }
    }

    fn start(&self, endpoint: Endpoint) -> Result<Running, String> {
        let server = bind(endpoint).map_err(|e| match self.player.language() {
            Lang::De => format!(
                "Die Fernbedienung konnte unter {} nicht gestartet werden: {e}",
                endpoint.socket()
            ),
            Lang::En => format!(
                "The remote control could not be started at {}: {e}",
                endpoint.socket()
            ),
        })?;
        let server = Arc::new(server);
        let stop = Arc::new(AtomicBool::new(false));
        let workers = (0..WORKERS)
            .filter_map(|i| {
                let (server, stop) = (Arc::clone(&server), Arc::clone(&stop));
                let (player, assets) = (Arc::clone(&self.player), Arc::clone(&self.assets));
                thread::Builder::new()
                    .name(format!("remote-{i}"))
                    .spawn(move || serve(&server, &stop, &player, &assets))
                    .ok()
            })
            .collect();
        Ok(Running {
            server,
            stop,
            workers,
        })
    }

    fn stop(running: &mut Option<Running>) {
        if let Some(old) = running.take() {
            old.stop.store(true, Ordering::Relaxed);
            old.server.unblock();
            for worker in old.workers {
                let _ = worker.join();
            }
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

    pub fn info(&self) -> RemoteInfo {
        let enabled = lock(&self.running).is_some();
        let endpoint = *lock(&self.endpoint);
        RemoteInfo {
            enabled,
            address: endpoint.address.to_string(),
            port: endpoint.port,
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
        Player::new(MpvOptions {
            binary: "mpv-das-es-nicht-gibt".into(),
            extra_args: Vec::new(),
            video_window: None,
        })
        .unwrap()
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
        };
        let response = handle(player, &assets(), &request);
        let value = serde_json::from_slice(&response.body).unwrap_or(Value::Null);
        (response.status, value)
    }

    #[test]
    fn state_is_served_in_camel_case() {
        let (status, state) = call(&player(), "GET", "/api/state", "");
        assert_eq!(status, 200);
        assert_eq!(state["playing"], false);
        assert_eq!(state["slots"].as_array().map(Vec::len), Some(2));
        assert_eq!(state["slots"][1]["offsetMs"], 0.0);
        assert!(state["slots"][1]["driftMs"].is_null());
        assert_eq!(state["slots"][1]["device"], "auto");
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
        assert_eq!(state["slots"][0]["volume"], 100.0);
    }

    #[test]
    fn outputs_are_added_and_removed() {
        let player = player();
        // With two outputs none can go.
        assert_eq!(call(&player, "DELETE", "/api/slots/1", "").0, 422);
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

    #[test]
    fn server_answers_over_the_network_and_frees_the_port() {
        use std::io::Write;
        let port = 47_420;
        let endpoint = Endpoint {
            port,
            ..Endpoint::default()
        };
        let remote = Remote::new(Arc::new(player()), assets(), endpoint);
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
                port: 8080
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
        let remote = Remote::new(Arc::new(player()), assets(), first);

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
