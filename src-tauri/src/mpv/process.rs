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
    ];
    if let Some(ytdl) = ytdl {
        args.push(format!(
            "--script-opts-append=ytdl_hook-ytdl_path={}",
            ytdl.display()
        ));
    }
    args
}

struct Connection {
    reader: BufReader<Box<dyn Read + Send>>,
    writer: Box<dyn Write + Send>,
}

#[cfg(unix)]
fn connect(path: &Path) -> io::Result<Connection> {
    let stream = std::os::unix::net::UnixStream::connect(path)?;
    stream.set_read_timeout(Some(REPLY_TIMEOUT))?;
    let reader = stream.try_clone()?;
    Ok(Connection {
        reader: BufReader::new(Box::new(reader)),
        writer: Box::new(stream),
    })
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
    Ok(Connection {
        reader: BufReader::new(Box::new(reader)),
        writer: Box::new(pipe),
    })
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
        let dir = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        dir.join(format!("{unique}.sock"))
    }
}

pub struct Mpv {
    child: Child,
    connection: Connection,
    next_request: u64,
    ipc_path: PathBuf,
}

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
        })
    }

    /// Sends one command and waits for its answer.
    pub fn command(&mut self, args: &[Value]) -> Result<Value> {
        self.next_request += 1;
        let request_id = self.next_request;
        self.connection
            .writer
            .write_all(encode_command(request_id, args).as_bytes())?;
        self.connection.writer.flush()?;
        let mut line = String::new();
        loop {
            line.clear();
            if self.connection.reader.read_line(&mut line)? == 0 {
                return Err(AppError::Ipc(io::ErrorKind::UnexpectedEof.into()));
            }
            if line.trim().is_empty() {
                continue;
            }
            match parse_message(line.trim())? {
                Message::Reply {
                    request_id: id,
                    result,
                } if id == request_id => {
                    return result.map_err(AppError::Mpv);
                }
                // Events and answers to abandoned requests.
                _ => {}
            }
        }
    }

    /// Waits for the next event whose name is in `names` and returns that name,
    /// or `None` if none arrives in time. Must follow the command that causes
    /// the event directly: events read while another command waits for its
    /// answer are dropped.
    pub fn wait_for_event(&mut self, names: &[&str], timeout: Duration) -> Result<Option<String>> {
        let deadline = Instant::now() + timeout;
        let mut line = String::new();
        while Instant::now() < deadline {
            line.clear();
            match self.connection.reader.read_line(&mut line) {
                Ok(0) => return Err(AppError::Ipc(io::ErrorKind::UnexpectedEof.into())),
                Ok(_) => {}
                // The read timeout only means mpv was quiet for a while.
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    continue;
                }
                Err(e) => return Err(AppError::Ipc(e)),
            }
            if line.trim().is_empty() {
                continue;
            }
            if let Message::Event { name } = parse_message(line.trim())?
                && names.contains(&name.as_str())
            {
                return Ok(Some(name));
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
