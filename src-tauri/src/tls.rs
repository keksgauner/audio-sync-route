//! HTTPS for the remote control: a certificate the app makes for itself or
//! one from the user's own files, and a front that takes all connections and hands them on to the plain
//! server, which listens on this machine only.
//!
//! The front is there without HTTPS as well: it ends every connection the
//! moment the remote control is switched off or over, and tells a browser that
//! comes with the wrong kind of address the right one.

use std::fs;
use std::io;
use std::net::{SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rcgen::{CertificateParams, DnType, KeyPair};
use serde::{Deserialize, Serialize};

use crate::lang::Lang;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, copy_bidirectional};
use tokio::net::TcpStream;
use tokio::sync::{Semaphore, oneshot};
use tokio_rustls::TlsAcceptor;
use tokio_rustls::rustls::ServerConfig;
use tokio_rustls::rustls::crypto::{CryptoProvider, ring};
use tokio_rustls::rustls::pki_types::pem::PemObject;
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer};

const FILE_NAME: &str = "remote-certificate.json";
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// Apple devices refuse certificates that are valid for longer than 825 days.
const VALID_DAYS: u32 = 800;
/// Made anew this long before it runs out.
const RENEW_DAYS: u32 = 30;
/// How long a browser may take to begin.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_CONNECTIONS: usize = 128;
/// First byte of an encrypted connection; plain HTTP starts with a letter.
const TLS_HANDSHAKE: u8 = 0x16;

/// `ring` lacks the post-quantum key exchange, but unlike the alternative it
/// builds on Windows without further tools. For a home network that will do.
#[allow(deprecated)]
pub(crate) fn provider() -> CryptoProvider {
    ring::default_provider()
}

type Outcome<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// Where the certificate comes from.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Source {
    /// The app issues one for itself and keeps it.
    #[default]
    Generated,
    /// The user's own, as PEM files. Without `key` the key is looked for in
    /// the certificate's file.
    Files {
        certificate: PathBuf,
        key: Option<PathBuf>,
    },
}

/// Why the user's own files cannot be used.
#[derive(Debug, PartialEq, Eq)]
pub enum FileError {
    Unreadable(PathBuf),
    NoCertificate(PathBuf),
    NoKey(PathBuf),
    /// Certificate and key do not belong together, or are of a kind that is not supported.
    Unusable,
}

impl FileError {
    pub fn message(&self, lang: Lang) -> String {
        let path = |path: &Path| path.display().to_string();
        match (self, lang) {
            (Self::Unreadable(file), Lang::De) => {
                format!("Die Datei lässt sich nicht lesen: {}", path(file))
            }
            (Self::Unreadable(file), Lang::En) => {
                format!("The file cannot be read: {}", path(file))
            }
            (Self::NoCertificate(file), Lang::De) => {
                format!("In der Datei steht kein Zertifikat im PEM-Format: {}", path(file))
            }
            (Self::NoCertificate(file), Lang::En) => {
                format!("The file holds no certificate in PEM format: {}", path(file))
            }
            (Self::NoKey(file), Lang::De) => {
                format!("In der Datei steht kein privater Schlüssel im PEM-Format: {}", path(file))
            }
            (Self::NoKey(file), Lang::En) => {
                format!("The file holds no private key in PEM format: {}", path(file))
            }
            (Self::Unusable, Lang::De) => {
                "Zertifikat und Schlüssel passen nicht zusammen oder sind von einer Art, die nicht unterstützt wird.".to_string()
            }
            (Self::Unusable, Lang::En) => {
                "Certificate and key do not belong together or are of a kind that is not supported.".to_string()
            }
        }
    }
}

impl std::fmt::Display for FileError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message(Lang::En))
    }
}

impl std::error::Error for FileError {}

/// Kept between starts: a browser that was told to trust the certificate
/// would otherwise ask again each time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Identity {
    /// The names and addresses it is good for.
    names: Vec<String>,
    /// Seconds since 1970.
    created: u64,
    certificate: String,
    key: String,
}

fn since_1970(now: SystemTime) -> u64 {
    now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

impl Identity {
    fn create(names: Vec<String>, now: SystemTime) -> Outcome<Self> {
        let mut params = CertificateParams::new(names.clone())?;
        params
            .distinguished_name
            .push(DnType::CommonName, "Video Audio Sync Route");
        // A day back, for devices whose clock is a little behind.
        params.not_before = (now - DAY).into();
        params.not_after = (now + DAY * VALID_DAYS).into();
        let key = KeyPair::generate()?;
        Ok(Self {
            names,
            created: since_1970(now),
            certificate: params.self_signed(&key)?.pem(),
            key: key.serialize_pem(),
        })
    }

    fn serves(&self, wanted: &[String], now: SystemTime) -> bool {
        let now = since_1970(now);
        let good_for = DAY.as_secs() * u64::from(VALID_DAYS - RENEW_DAYS);
        wanted.iter().all(|name| self.names.contains(name))
            && self.created <= now
            && now - self.created < good_for
    }

    /// The certificate kept in `dir`, or a new one if there is none yet, it
    /// runs out, or this machine has an address it does not name.
    pub fn load(dir: &Path, addresses: &[String]) -> Outcome<Self> {
        let now = SystemTime::now();
        let mut names = vec!["localhost".to_string(), "127.0.0.1".to_string()];
        for address in addresses {
            if !names.contains(address) {
                names.push(address.clone());
            }
        }
        let path = dir.join(FILE_NAME);
        let kept: Option<Self> = fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok());
        if let Some(kept) = kept.filter(|kept| kept.serves(&names, now)) {
            return Ok(kept);
        }
        let identity = Self::create(names, now)?;
        fs::create_dir_all(dir)?;
        write_private(&path, &serde_json::to_vec_pretty(&identity)?)?;
        Ok(identity)
    }

    /// The user's own certificate, read from PEM files. The certificate's
    /// file may hold the whole chain, its own certificate first.
    pub fn from_files(certificate: &Path, key: Option<&Path>) -> Result<Self, FileError> {
        let read = |path: &Path| {
            fs::read_to_string(path).map_err(|_| FileError::Unreadable(path.to_path_buf()))
        };
        let chain = read(certificate)?;
        let has_certificate = CertificateDer::pem_slice_iter(chain.as_bytes())
            .next()
            .is_some_and(|first| first.is_ok());
        if !has_certificate {
            return Err(FileError::NoCertificate(certificate.to_path_buf()));
        }
        let key_path = key.unwrap_or(certificate);
        let key = match key {
            Some(path) => read(path)?,
            None => chain.clone(),
        };
        if PrivateKeyDer::from_pem_slice(key.as_bytes()).is_err() {
            return Err(FileError::NoKey(key_path.to_path_buf()));
        }
        let identity = Self {
            names: Vec::new(),
            created: 0,
            certificate: chain,
            key,
        };
        identity.config().map_err(|_| FileError::Unusable)?;
        Ok(identity)
    }

    /// The certificate for `source`: the user's files, or the app's own in `dir`.
    pub fn of(source: &Source, dir: &Path, addresses: &[String]) -> Outcome<Self> {
        match source {
            Source::Generated => Self::load(dir, addresses),
            Source::Files { certificate, key } => {
                Ok(Self::from_files(certificate, key.as_deref())?)
            }
        }
    }

    fn config(&self) -> Outcome<ServerConfig> {
        let chain = CertificateDer::pem_slice_iter(self.certificate.as_bytes())
            .collect::<Result<Vec<_>, _>>()?;
        let key = PrivateKeyDer::from_pem_slice(self.key.as_bytes())?;
        let mut config = ServerConfig::builder_with_provider(Arc::new(provider()))
            .with_safe_default_protocol_versions()?
            .with_no_client_auth()
            .with_single_cert(chain, key)?;
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(config)
    }
}

/// Writes a file only this user can read, whole or not at all.
fn write_private(path: &Path, content: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let temporary = path.with_extension("tmp");
    // A leftover would keep its own permissions.
    let _ = fs::remove_file(&temporary);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(&temporary)?.write_all(content)?;
    fs::rename(temporary, path)
}

/// Takes the connections of browsers until dropped.
pub struct Front {
    stop: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Front {
    /// Takes connections on `listener` and hands them on to `inner`: with
    /// `https` the encrypted ones, else the plain ones. The others are told
    /// the right address, for which encrypted ones need an `identity` too.
    pub fn start(
        listener: TcpListener,
        inner: SocketAddr,
        identity: Option<&Identity>,
        https: bool,
    ) -> Outcome<Self> {
        let acceptor = identity
            .map(Identity::config)
            .transpose()?
            .map(|config| TlsAcceptor::from(Arc::new(config)));
        listener.set_nonblocking(true)?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let listener = {
            let _inside = runtime.enter();
            tokio::net::TcpListener::from_std(listener)?
        };
        let (stop, stopped) = oneshot::channel();
        let thread = thread::Builder::new()
            .name("remote-tls".to_string())
            .spawn(move || {
                runtime.block_on(async {
                    tokio::spawn(accept(listener, inner, acceptor, https));
                    let _ = stopped.await;
                });
                // Dropping the runtime ends every connection.
            })?;
        Ok(Self {
            stop: Some(stop),
            thread: Some(thread),
        })
    }
}

impl Drop for Front {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

async fn accept(
    listener: tokio::net::TcpListener,
    inner: SocketAddr,
    acceptor: Option<TlsAcceptor>,
    https: bool,
) {
    let places = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    loop {
        let Ok(place) = Arc::clone(&places).acquire_owned().await else {
            return;
        };
        let Ok((stream, _)) = listener.accept().await else {
            // Out of file handles, for example: not at full speed.
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        let acceptor = acceptor.clone();
        tokio::spawn(async move {
            // A connection that breaks off concerns only its browser.
            let _ = serve(stream, inner, acceptor, https).await;
            drop(place);
        });
    }
}

async fn serve(
    mut stream: TcpStream,
    inner: SocketAddr,
    acceptor: Option<TlsAcceptor>,
    https: bool,
) -> io::Result<()> {
    let mut first = [0; 1];
    tokio::time::timeout(HANDSHAKE_TIMEOUT, stream.peek(&mut first)).await??;
    if first[0] != TLS_HANDSHAKE {
        if https {
            return tokio::time::timeout(HANDSHAKE_TIMEOUT, redirect(&mut stream, "https")).await?;
        }
        return pass_on(&mut stream, inner).await;
    }
    let Some(acceptor) = acceptor else {
        return Ok(());
    };
    let mut encrypted = tokio::time::timeout(HANDSHAKE_TIMEOUT, acceptor.accept(stream)).await??;
    if !https {
        return tokio::time::timeout(HANDSHAKE_TIMEOUT, redirect(&mut encrypted, "http")).await?;
    }
    pass_on(&mut encrypted, inner).await
}

async fn pass_on(
    outer: &mut (impl AsyncRead + AsyncWrite + Unpin),
    inner: SocketAddr,
) -> io::Result<()> {
    let mut plain = TcpStream::connect(inner).await?;
    let _ = plain.set_nodelay(true);
    copy_bidirectional(outer, &mut plain).await?;
    Ok(())
}

/// Someone comes with `http` where it is `https` now, or the other way
/// round: send them to the right address.
async fn redirect(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    scheme: &str,
) -> io::Result<()> {
    let mut request = Vec::new();
    let mut buffer = [0; 1024];
    while request.len() < 8 * 1024 && !request.windows(4).any(|end| end == b"\r\n\r\n") {
        match stream.read(&mut buffer).await? {
            0 => break,
            count => request.extend_from_slice(&buffer[..count]),
        }
    }
    let answer = match other_address(&String::from_utf8_lossy(&request), scheme) {
        Some(address) => format!(
            "HTTP/1.1 307 Temporary Redirect\r\nLocation: {address}\r\nCache-Control: no-store\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        ),
        None => {
            "HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
        }
    };
    stream.write_all(answer.as_bytes()).await?;
    stream.shutdown().await
}

/// The address of a request with another scheme, from its first line and `Host`.
fn other_address(request: &str, scheme: &str) -> Option<String> {
    let mut lines = request.split("\r\n");
    let path = lines.next()?.split(' ').nth(1)?;
    let host = lines
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("host"))?
        .1
        .trim();
    (path.starts_with('/') && !host.is_empty() && !host.contains(['/', ' ']))
        .then(|| format!("{scheme}://{host}{path}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "audio-sync-route-tls-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn the_certificate_is_kept_until_an_address_is_missing() {
        let dir = scratch("kept");
        let first = Identity::load(&dir, &["192.168.1.5".to_string()]).unwrap();
        assert_eq!(first, Identity::load(&dir, &[]).unwrap());
        let other = Identity::load(&dir, &["10.0.0.7".to_string()]).unwrap();
        assert_ne!(first.certificate, other.certificate);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.join(FILE_NAME))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn it_is_renewed_before_it_runs_out() {
        let now = SystemTime::now();
        let identity = Identity::create(vec!["localhost".to_string()], now).unwrap();
        assert!(identity.serves(&[], now + DAY * 700));
        assert!(!identity.serves(&[], now + DAY * 790));
    }

    #[test]
    fn requests_are_sent_to_the_address_with_the_other_scheme() {
        assert_eq!(
            other_address(
                "GET /a?b=1 HTTP/1.1\r\nhost: 192.168.1.5:7420\r\n\r\n",
                "https"
            )
            .as_deref(),
            Some("https://192.168.1.5:7420/a?b=1")
        );
        assert_eq!(other_address("GET / HTTP/1.1\r\n\r\n", "http"), None);
        assert_eq!(other_address("Unsinn", "https"), None);
    }
}
