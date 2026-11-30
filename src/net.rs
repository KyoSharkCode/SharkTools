//! Talking to GitHub: small text requests and verified downloads.

use crate::i18n::{tr, trf};
use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::catalog::OWNER;

/// Where SharkTools looks things up. The defaults are GitHub's addresses.
#[derive(Clone, Debug)]
pub struct Endpoints {
    /// Releases API: `{api}/repos/{owner}/{repo}/releases/latest`.
    pub api: String,
    /// Raw files of a repository: `{raw}/{owner}/{repo}/{branch}/{path}`.
    pub raw: String,
    /// Every installer and icon must come from an address that starts like this.
    pub download_prefixes: Vec<String>,
}

impl Default for Endpoints {
    fn default() -> Self {
        Endpoints {
            api: "https://api.github.com".into(),
            raw: "https://raw.githubusercontent.com".into(),
            download_prefixes: vec![
                format!("https://github.com/{OWNER}/"),
                format!("https://raw.githubusercontent.com/{OWNER}/"),
            ],
        }
    }
}

impl Endpoints {
    /// GitHub, unless `SHARKTOOLS_SERVIDOR` names another server that answers
    /// like it (to try releases before publishing them).
    pub fn from_env() -> Self {
        match std::env::var("SHARKTOOLS_SERVIDOR") {
            Ok(server) if !server.trim().is_empty() => Endpoints::single_server(server.trim()),
            _ => Endpoints::default(),
        }
    }

    /// One server playing every role, as the tests and trial runs use.
    pub fn single_server(server: &str) -> Self {
        let server = server.trim_end_matches('/').to_string();
        Endpoints { api: server.clone(), raw: server.clone(), download_prefixes: vec![format!("{server}/")] }
    }

    pub fn allows_download(&self, url: &str) -> bool {
        self.download_prefixes.iter().any(|prefix| url.starts_with(prefix.as_str()))
    }
}

#[derive(Debug, PartialEq)]
pub enum NetError {
    /// The server answered with this status.
    Status(u16),
    /// No answer: offline, timeout, etc.
    Connection(String),
    /// The download does not match what the release announced.
    Corrupt(String),
    /// Could not write the file.
    Disk(String),
    Cancelled,
}

impl std::fmt::Display for NetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NetError::Status(403 | 429) => {
                write!(f, "{}", tr("GitHub pide esperar un rato antes de volver a preguntar. Inténtalo más tarde.", "GitHub asks to wait a while before asking again. Try later."))
            }
            NetError::Status(code) => write!(f, "{}", trf("El servidor respondió con un error ({}).", "The server answered with an error ({}).", &[&code.to_string()])),
            NetError::Connection(_) => write!(f, "{}", tr("No se pudo conectar. ¿Hay conexión a internet?", "Could not connect. Is there an internet connection?")),
            NetError::Corrupt(detail) => write!(f, "{}", trf("La descarga no es correcta ({}). Inténtalo de nuevo.", "The download is not right ({}). Try again.", &[detail])),
            NetError::Disk(detail) => write!(f, "{}", trf("No se pudo guardar la descarga: {}", "Could not save the download: {}", &[detail])),
            NetError::Cancelled => write!(f, "{}", tr("Descarga cancelada.", "Download cancelled.")),
        }
    }
}

/// An HTTP client that identifies itself as SharkTools.
#[derive(Clone)]
pub struct Http {
    agent: ureq::Agent,
}

impl Default for Http {
    fn default() -> Self {
        Self::new()
    }
}

impl Http {
    pub fn new() -> Self {
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::NativeTls)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        let agent = ureq::Agent::config_builder()
            .tls_config(tls)
            .user_agent(concat!("SharkTools/", env!("CARGO_PKG_VERSION")))
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(20)))
            .timeout_per_read(Some(Duration::from_secs(30)))
            .build()
            .new_agent();
        Http { agent }
    }

    /// A small text document (JSON). Anything over 4 MB is refused.
    pub fn get_text(&self, url: &str) -> Result<String, NetError> {
        let mut response = self
            .agent
            .get(url)
            .header("Accept", "application/vnd.github+json, application/json, text/plain")
            .call()
            .map_err(|error| NetError::Connection(error.to_string()))?;
        let status = response.status().as_u16();
        if status != 200 {
            return Err(NetError::Status(status));
        }
        response
            .body_mut()
            .with_config()
            .limit(4 * 1024 * 1024)
            .read_to_string()
            .map_err(|error| NetError::Connection(error.to_string()))
    }

    /// A small binary file (an icon). Anything over `limit` bytes is refused.
    pub fn get_bytes(&self, url: &str, limit: u64) -> Result<Vec<u8>, NetError> {
        let mut response = self.agent.get(url).call().map_err(|error| NetError::Connection(error.to_string()))?;
        let status = response.status().as_u16();
        if status != 200 {
            return Err(NetError::Status(status));
        }
        response
            .body_mut()
            .with_config()
            .limit(limit)
            .read_to_vec()
            .map_err(|error| NetError::Connection(error.to_string()))
    }

    /// Downloads `url` to `destination` and checks its size and SHA-256.
    ///
    /// The data goes to a `.parcial` file next to the destination and only takes
    /// the final name once verified, so a file with the final name is always
    /// complete. `progress` receives the bytes received so far.
    pub fn download(
        &self,
        url: &str,
        destination: &Path,
        size: u64,
        sha256: &str,
        cancel: &AtomicBool,
        mut progress: impl FnMut(u64),
    ) -> Result<(), NetError> {
        let disk = |error: std::io::Error| NetError::Disk(error.to_string());
        if let Some(folder) = destination.parent() {
            fs::create_dir_all(folder).map_err(disk)?;
        }
        let mut partial = destination.as_os_str().to_owned();
        partial.push(".parcial");
        let partial = Path::new(&partial);

        let result = (|| {
            let response = self.agent.get(url).call().map_err(|error| NetError::Connection(error.to_string()))?;
            let status = response.status().as_u16();
            if status != 200 {
                return Err(NetError::Status(status));
            }
            let mut reader = response.into_body().into_with_config().limit(size.saturating_add(1)).reader();
            let mut file = fs::File::create(partial).map_err(disk)?;
            let mut hasher = Sha256::new();
            let mut buffer = vec![0u8; 256 * 1024];
            let mut received = 0u64;
            loop {
                if cancel.load(Ordering::Relaxed) {
                    return Err(NetError::Cancelled);
                }
                let count = reader.read(&mut buffer).map_err(|error| NetError::Connection(error.to_string()))?;
                if count == 0 {
                    break;
                }
                received += count as u64;
                if received > size {
                    return Err(NetError::Corrupt(tr("pesa más de lo anunciado", "it is bigger than announced").into()));
                }
                hasher.update(&buffer[..count]);
                file.write_all(&buffer[..count]).map_err(disk)?;
                progress(received);
            }
            file.flush().map_err(disk)?;
            if received != size {
                return Err(NetError::Corrupt(tr("está incompleta", "it is incomplete").into()));
            }
            let digest: String = hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
            if !digest.eq_ignore_ascii_case(sha256) {
                return Err(NetError::Corrupt(tr("su huella no coincide", "its fingerprint does not match").into()));
            }
            Ok(())
        })();

        match result {
            Ok(()) => {
                let _ = fs::remove_file(destination);
                fs::rename(partial, destination).map_err(disk)
            }
            Err(error) => {
                let _ = fs::remove_file(partial);
                Err(error)
            }
        }
    }
}

/// SHA-256 of a file already on disk, in lowercase hexadecimal.
pub fn file_sha256(path: &Path) -> Option<String> {
    let mut file = fs::File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 256 * 1024];
    loop {
        let count = file.read(&mut buffer).ok()?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    Some(hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}
