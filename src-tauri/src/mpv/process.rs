//! One running mpv instance, controlled over its JSON IPC channel.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::protocol::{Message, PROPERTY_UNAVAILABLE, encode_command, parse_message};
use crate::error::{AppError, Result};
use crate::log::{self, Level};

/// How long mpv gets to open its IPC channel after starting.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
/// How long a single command may take to be answered.
#[cfg(unix)]
const REPLY_TIMEOUT: Duration = Duration::from_secs(2);

static INSTANCE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Where to find the mpv executable: next to our own binary (bundled, Windows)
/// or on the PATH.
pub fn locate_binary() -> PathBuf {
    let name = if cfg!(windows) { "mpv.exe" } else { "mpv" };
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    {
        for candidate in [dir.join(name), dir.join("mpv").join(name)] {
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    PathBuf::from(name)
}

/// yt-dlp lying next to `mpv`, as in the Windows installers. mpv uses it to
/// play pages of video sites. `None` leaves mpv to look on the PATH itself.
pub fn locate_ytdl(mpv: &Path) -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "yt-dlp.exe"
    } else {
        "yt-dlp"
    };
    let candidate = mpv.parent()?.join(name);
    candidate.is_file().then_some(candidate)
}

/// What mpv needs to open a stream, the same for playing it and for writing
/// its sound for browsers: both must arrive at the same video and tracks.
pub(crate) fn stream_args(ytdl: Option<&Path>) -> Vec<String> {
    let mut args = vec![
        // Give up on a dead address before the user does.
        "--network-timeout=15".to_string(),
        // Of a playlist only the first video is wanted; do not list them all.
        "--ytdl-raw-options-append=playlist-items=1".to_string(),
        // What is live goes on for days: only the last stretch of it is kept.
        "--demuxer-max-bytes=64MiB".to_string(),
        "--demuxer-max-back-bytes=16MiB".to_string(),
    ];
    let used = ytdl.unwrap_or(Path::new("yt-dlp"));
    args.extend(crate::ytdl::raw_options(&crate::ytdl::arguments_for(used)));
    if let Some(ytdl) = ytdl {
        args.push(format!(
            "--script-opts-append=ytdl_hook-ytdl_path={}",
            ytdl.display()
        ));
    }
    args
}

/// What mpv needs to open a video the app fetches itself: its server on this
/// machine answers only once the part asked for has arrived.
pub(crate) fn fetched_args() -> Vec<String> {
    vec!["--network-timeout=0".to_string(), "--ytdl=no".to_string()]
}

/// mpv has a proxy from the environment ask for addresses of this machine as
/// well, which it cannot reach.
pub(crate) fn reach_this_machine(command: &mut Command) {
    let mut names = std::env::var("no_proxy").unwrap_or_default();
    if !names.is_empty() {
        names.push(',');
    }
    names.push_str("127.0.0.1");
    command.env("no_proxy", names);
}

struct Connection {
    reader: BufReader<Box<dyn Read + Send>>,
    writer: Box<dyn Write + Send>,
    /// What has arrived of the next line. Kept when mpv pauses in the middle
    /// of one: thrown away, the rest of it would be taken for an answer.
    line: Vec<u8>,
}

impl Connection {
    fn new(reader: Box<dyn Read + Send>, writer: Box<dyn Write + Send>) -> Self {
        Self {
            reader: BufReader::new(reader),
            writer,
            line: Vec::new(),
        }
    }

    /// The next message, without empty lines.
    fn next(&mut self) -> Result<Message> {
        loop {
            // Without an end of line mpv is gone.
            self.reader.read_until(b'\n', &mut self.line)?;
            if self.line.last() != Some(&b'\n') {
                return Err(AppError::Ipc(io::ErrorKind::UnexpectedEof.into()));
            }
            let line = std::mem::take(&mut self.line);
            let line = String::from_utf8_lossy(&line);
            if !line.trim().is_empty() {
                return parse_message(line.trim());
            }
        }
    }
}

/// The read timeout only means that mpv was quiet for a while.
fn is_timeout(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

#[cfg(unix)]
fn connect(path: &Path) -> io::Result<Connection> {
    let stream = std::os::unix::net::UnixStream::connect(path)?;
    stream.set_read_timeout(Some(REPLY_TIMEOUT))?;
    let reader = stream.try_clone()?;
    Ok(Connection::new(Box::new(reader), Box::new(stream)))
}

// A named pipe opens like a file. Reads and writes never overlap because every
// command is written and answered under one `&mut self`.
#[cfg(windows)]
fn connect(path: &Path) -> io::Result<Connection> {
    let pipe = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)?;
    let reader = pipe.try_clone()?;
    Ok(Connection::new(Box::new(reader), Box::new(pipe)))
}

/// Where files for this run lie that nobody else should write to.
pub(crate) fn runtime_dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from)
}

fn ipc_path() -> PathBuf {
    let unique = format!(
        "audio-sync-route-{}-{}",
        std::process::id(),
        INSTANCE_COUNTER.fetch_add(1, Ordering::Relaxed)
    );
    if cfg!(windows) {
        PathBuf::from(format!(r"\\.\pipe\{unique}"))
    } else {
        runtime_dir().join(format!("{unique}.sock"))
    }
}

pub struct Mpv {
    child: Child,
    connection: Connection,
    next_request: u64,
    ipc_path: PathBuf,
    /// What the log calls it.
    label: String,
    /// Commands in a row it did not answer in time.
    misses: u32,
    /// What its script had for the app and nobody has taken yet.
    script_messages: Vec<Vec<String>>,
}

/// An mpv that lets this many commands in a row go unanswered is given up.
const MAX_MISSES: u32 = 8;

impl Mpv {
    /// Starts mpv idle and paused, with `args` on top of the options every
    /// instance needs, and connects to it.
    pub fn spawn(binary: &Path, args: &[String]) -> Result<Self> {
        let ipc_path = ipc_path();
        let mut command = Command::new(binary);
        command
            .arg("--no-config")
            .arg("--idle=yes")
            .arg("--keep-open=yes")
            .arg("--pause=yes")
            .arg("--hr-seek=yes")
            .arg("--no-terminal")
            .arg(format!("--input-ipc-server={}", ipc_path.display()))
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // Drawing into a window of the app (`--wid`) works with X11 only. On a
        // Wayland desktop mpv would otherwise pick Wayland and ignore it.
        if args.iter().any(|arg| arg.starts_with("--wid=")) {
            command.env_remove("WAYLAND_DISPLAY");
        }
        reach_this_machine(&mut command);
        crate::tools::keep_quiet(&mut command, binary);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command.spawn().map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => AppError::MpvNotFound,
            _ => AppError::Spawn(e),
        })?;

        let deadline = Instant::now() + CONNECT_TIMEOUT;
        let connection = loop {
            match connect(&ipc_path) {
                Ok(connection) => break connection,
                Err(error) => {
                    let exited = matches!(child.try_wait(), Ok(Some(_)));
                    if exited || Instant::now() > deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(AppError::Ipc(error));
                    }
                    thread::sleep(Duration::from_millis(25));
                }
            }
        };
        Ok(Self {
            child,
            connection,
            next_request: 0,
            ipc_path,
            label: "mpv".to_string(),
            misses: 0,
            script_messages: Vec::new(),
        })
    }

    /// Has mpv's warnings written to the log, under `label`.
    pub fn log_as(&mut self, label: String) {
        self.label = label;
        // An mpv that cannot do this still plays.
        let _ = self.command(&[json!("request_log_messages"), json!("warn")]);
    }

    /// Whether the player is gone for good after `error`, and not just slow
    /// to answer or unwilling to do one thing. Notes the reason in the log.
    pub fn is_gone(&mut self, error: &AppError) -> bool {
        if let Ok(Some(status)) = self.child.try_wait() {
            // Closing its window ends mpv without a fault.
            let level = if status.success() {
                Level::Info
            } else {
                Level::Error
            };
            log::add(level, &self.label, &format!("mpv has ended: {status}"));
            return true;
        }
        let broken = matches!(error, AppError::Ipc(cause) if !is_timeout(cause));
        let gone = broken || self.misses >= MAX_MISSES;
        if gone {
            log::error(&self.label, format!("mpv is given up: {error}"));
        } else {
            log::warning(&self.label, format!("no usable answer from mpv: {error}"));
        }
        gone
    }

    fn note(&self, error: bool, text: &str) {
        let level = if error { Level::Error } else { Level::Warning };
        log::add(level, &self.label, text);
    }

    /// Sends one command and waits for its answer.
    pub fn command(&mut self, args: &[Value]) -> Result<Value> {
        self.next_request += 1;
        let request_id = self.next_request;
        self.connection
            .writer
            .write_all(encode_command(request_id, args).as_bytes())?;
        self.connection.writer.flush()?;
        loop {
            let message = self.connection.next().inspect_err(|error| {
                if matches!(error, AppError::Ipc(cause) if is_timeout(cause)) {
                    self.misses += 1;
                }
            })?;
            match message {
                Message::Reply {
                    request_id: id,
                    result,
                } if id == request_id => {
                    self.misses = 0;
                    return result.map_err(AppError::Mpv);
                }
                Message::Log { error, text } => self.note(error, &text),
                Message::Script { args } => self.script_messages.push(args),
                // Events and answers to abandoned requests.
                _ => {}
            }
        }
    }

    /// What its script had for the app until the last answer to a command.
    pub fn take_script_messages(&mut self) -> Vec<Vec<String>> {
        std::mem::take(&mut self.script_messages)
    }

    /// Waits for the next event whose name is in `names` and returns that name,
    /// or `None` if none arrives in time. Must follow the command that causes
    /// the event directly: events read while another command waits for its
    /// answer are dropped.
    pub fn wait_for_event(&mut self, names: &[&str], timeout: Duration) -> Result<Option<String>> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            match self.connection.next() {
                Err(AppError::Ipc(error)) if is_timeout(&error) => {}
                Err(error) => return Err(error),
                Ok(Message::Event { name }) if names.contains(&name.as_str()) => {
                    return Ok(Some(name));
                }
                Ok(Message::Log { error, text }) => self.note(error, &text),
                Ok(Message::Script { args }) => self.script_messages.push(args),
                Ok(_) => {}
            }
        }
        Ok(None)
    }

    pub fn set(&mut self, property: &str, value: impl Into<Value>) -> Result<()> {
        self.command(&[json!("set_property"), json!(property), value.into()])
            .map(drop)
    }

    /// The property's value, or `None` while mpv has none (e.g. no file loaded).
    pub fn get(&mut self, property: &str) -> Result<Option<Value>> {
        match self.command(&[json!("get_property"), json!(property)]) {
            Ok(value) => Ok(Some(value)),
            Err(AppError::Mpv(message)) if message == PROPERTY_UNAVAILABLE => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub fn get_f64(&mut self, property: &str) -> Result<Option<f64>> {
        Ok(self.get(property)?.and_then(|v| v.as_f64()))
    }

    pub fn get_bool(&mut self, property: &str) -> Result<Option<bool>> {
        Ok(self.get(property)?.and_then(|v| v.as_bool()))
    }

    /// Jumps to an exact position in seconds.
    pub fn seek(&mut self, seconds: f64) -> Result<()> {
        self.command(&[
            json!("seek"),
            json!(seconds.max(0.0)),
            json!("absolute+exact"),
        ])
        .map(drop)
    }
}

impl Drop for Mpv {
    fn drop(&mut self) {
        let _ = self.command(&[json!("quit")]);
        let _ = self.child.kill();
        let _ = self.child.wait();
        if cfg!(unix) {
            let _ = std::fs::remove_file(&self.ipc_path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gives its pieces one by one and is quiet for a while between them.
    struct Halting(Vec<Option<&'static [u8]>>);

    impl Read for Halting {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            match self.0.pop() {
                Some(Some(piece)) => {
                    buffer[..piece.len()].copy_from_slice(piece);
                    Ok(piece.len())
                }
                Some(None) => Err(io::ErrorKind::WouldBlock.into()),
                None => Ok(0),
            }
        }
    }

    #[test]
    fn an_answer_that_arrives_in_two_halves_is_put_together() {
        let pieces = vec![
            Some(&b"rror\":\"success\"}\n"[..]),
            None,
            Some(&b"\n{\"request_id\":3,\"e"[..]),
        ];
        let mut connection = Connection::new(Box::new(Halting(pieces)), Box::new(io::sink()));
        let quiet = connection.next().unwrap_err();
        assert!(matches!(quiet, AppError::Ipc(error) if is_timeout(&error)));
        assert_eq!(
            connection.next().unwrap(),
            Message::Reply {
                request_id: 3,
                result: Ok(Value::Null)
            }
        );
        let gone = connection.next().unwrap_err();
        assert!(matches!(gone, AppError::Ipc(error) if !is_timeout(&error)));
    }
}
