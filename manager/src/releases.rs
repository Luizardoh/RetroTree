//! Public GitHub Releases only. All URLs are constructed from the trusted
//! repository and parsed SemVer, never from arbitrary asset URLs.
use crate::{
    archive,
    contracts::*,
    local_packages::{Download, Store},
};
use reqwest::{
    blocking::Client,
    header::{LINK, RETRY_AFTER},
    redirect::Policy,
};
use semver::Version;
use serde::Deserialize;
use std::{
    io::{self, Read},
    path::PathBuf,
    sync::mpsc,
    time::Duration,
};

const API: &str = "https://api.github.com/repos/Luizardoh/RetroTree/releases";
const DOWNLOADS: &str = "https://github.com/Luizardoh/RetroTree/releases/download";
const MAX_PAGE: u64 = 8 * 1024 * 1024;
const MAX_PAGES: usize = 100;
const MAX_TOTAL: u64 = 32 * 1024 * 1024;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
}

pub struct Github {
    pub directory: PathBuf,
}

fn trusted_redirect(url: &reqwest::Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(
            url.host_str(),
            Some(
                "api.github.com"
                    | "github.com"
                    | "release-assets.githubusercontent.com"
                    | "objects.githubusercontent.com"
                    | "github-releases.githubusercontent.com"
            )
        )
}
fn client() -> Result<Client> {
    Client::builder()
        .https_only(true)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(45))
        .redirect(Policy::custom(|attempt| {
            if attempt.previous().len() >= 5 || !trusted_redirect(attempt.url()) {
                attempt.error("Redirección de GitHub no permitida")
            } else {
                attempt.follow()
            }
        }))
        .user_agent("RetroTree-Manager")
        .build()
        .map_err(|e| e.to_string())
}

// Network reads run off the caller so cancellation is observed even while a
// blocking HTTP request or socket read is waiting. Dropping the receiver stops
// the producer after its current bounded HTTP operation.
fn receive<T>(rx: &mpsc::Receiver<T>, cancel: &Cancellation) -> Result<T> {
    loop {
        cancel.check()?;
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(value) => return Ok(value),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err("Trabajador de red interrumpido".into());
            }
        }
    }
}
struct NetworkReader {
    rx: mpsc::Receiver<io::Result<Vec<u8>>>,
    chunk: io::Cursor<Vec<u8>>,
    cancel: Cancellation,
}
impl NetworkReader {
    fn new(mut response: reqwest::blocking::Response, cancel: &Cancellation) -> Self {
        let (tx, rx) = mpsc::sync_channel(2);
        std::thread::spawn(move || {
            let mut buf = [0u8; 32768];
            loop {
                let result = response.read(&mut buf).map(|n| buf[..n].to_vec());
                let done = result.as_ref().map_or(true, |b| b.is_empty());
                if tx.send(result).is_err() || done {
                    break;
                }
            }
        });
        Self {
            rx,
            chunk: io::Cursor::new(Vec::new()),
            cancel: cancel.clone(),
        }
    }
}
impl Read for NetworkReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        loop {
            self.cancel.check().map_err(io::Error::other)?;
            let n = self.chunk.read(buf)?;
            if n != 0 {
                return Ok(n);
            }
            let next = receive(&self.rx, &self.cancel).map_err(io::Error::other)??;
            if next.is_empty() {
                return Ok(0);
            }
            self.chunk = io::Cursor::new(next);
        }
    }
}
fn response(
    client: &Client,
    url: &str,
    cancel: &Cancellation,
) -> Result<reqwest::blocking::Response> {
    cancel.check()?;
    let client = client.clone();
    let url = url.to_owned();
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let result = client
            .get(url)
            .header("Accept", "application/vnd.github+json")
            .send();
        let _ = tx.send(result);
    });
    let response = receive(&rx, cancel)?.map_err(|e| {
        if e.is_timeout() {
            "GitHub: tiempo de espera agotado".into()
        } else if e.is_connect() {
            "GitHub: no se pudo conectar".into()
        } else {
            format!("GitHub: {e}")
        }
    })?;
    let status = response.status();
    if status.as_u16() == 429
        || (status.as_u16() == 403
            && response
                .headers()
                .get("x-ratelimit-remaining")
                .is_some_and(|v| v == "0"))
    {
        let retry = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("desconocido");
        return Err(format!(
            "GitHub: límite de consultas alcanzado (reintento: {retry})"
        ));
    }
    if !status.is_success() {
        return Err(format!("GitHub: HTTP {status}"));
    }
    Ok(response)
}
fn read_response(
    response: reqwest::blocking::Response,
    max: u64,
    cancel: &Cancellation,
) -> Result<Vec<u8>> {
    let mut response = NetworkReader::new(response, cancel);
    let mut out = Vec::new();
    let mut buf = [0u8; 32768];
    loop {
        cancel.check()?;
        let n = response
            .read(&mut buf)
            .map_err(|e| format!("Lectura de GitHub: {e}"))?;
        if n == 0 {
            break;
        }
        if out.len() as u64 + n as u64 > max {
            return Err("Respuesta demasiado grande".into());
        }
        out.extend_from_slice(&buf[..n]);
    }
    Ok(out)
}
fn candidates(releases: Vec<Release>, channel: &Channel) -> Vec<Package> {
    let mut seen = std::collections::HashSet::new();
    releases
        .into_iter()
        .filter(|r| !r.draft)
        .filter_map(|r| {
            let v = Version::parse(r.tag_name.strip_prefix('v')?).ok()?;
            if !crate::validation::permitted(&v, channel) {
                return None;
            }
            let name = archive::package_name(&v);
            if !r.assets.iter().any(|a| a.name == name)
                || !r.assets.iter().any(|a| a.name == format!("{name}.sha256"))
                || !seen.insert(v.to_string())
            {
                return None;
            }
            Some(Package {
                id: v.to_string(),
                version: v.to_string(),
                origin: Origin::Release,
            })
        })
        .collect()
}
fn list_from(
    client: &Client,
    api: &str,
    channel: &Channel,
    cancel: &Cancellation,
) -> Result<Vec<Package>> {
    let mut all = Vec::new();
    let mut bytes = 0u64;
    for page in 1..=MAX_PAGES {
        cancel.check()?;
        // Follow the existence of next, never its URL.
        let reply = response(client, &format!("{api}?per_page=100&page={page}"), cancel)?;
        let next = reply
            .headers()
            .get(LINK)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.split(',').any(|part| part.contains("rel=\"next\"")));
        let body = read_response(reply, MAX_PAGE.min(MAX_TOTAL - bytes), cancel)?;
        bytes += body.len() as u64;
        let page: Vec<Release> = serde_json::from_slice(&body)
            .map_err(|e| format!("Respuesta JSON de GitHub inválida: {e}"))?;
        all.extend(page);
        if !next {
            return Ok(candidates(all, channel));
        }
        if bytes >= MAX_TOTAL {
            return Err("Límite de respuestas de GitHub excedido".into());
        }
    }
    Err("Demasiadas páginas de releases; consulta incompleta".into())
}
fn download_from(
    client: &Client,
    base: &str,
    dir: &std::path::Path,
    p: &Package,
    cancel: &Cancellation,
    report: &Report,
) -> Result<Package> {
    let version = Version::parse(&p.version).map_err(|e| e.to_string())?;
    if p.origin != Origin::Release || p.id != version.to_string() {
        return Err("Release inválida".into());
    }
    Store::new(dir).fetch(&version, cancel, report, || {
        let name = archive::package_name(&version);
        let url = format!("{base}/v{version}/{name}");
        let checksum = read_response(
            response(client, &format!("{url}.sha256"), cancel)?,
            1024,
            cancel,
        )?;
        let text = std::str::from_utf8(&checksum).map_err(|e| e.to_string())?;
        let mut words = text.split_whitespace();
        let hash = words.next().ok_or("Checksum vacío")?;
        if hash.len() != 64
            || !hash.bytes().all(|b| b.is_ascii_hexdigit())
            || words.next() != Some(name.as_str())
            || words.next().is_some()
        {
            return Err("Checksum inválido".into());
        }
        let input = response(client, &url, cancel)?;
        let total = input.content_length();
        Ok(Download {
            checksum,
            input: Box::new(NetworkReader::new(input, cancel)),
            total,
        })
    })
}
impl Releases for Github {
    fn list(&self, channel: &Channel, cancel: &Cancellation) -> Result<Vec<Package>> {
        list_from(&client()?, API, channel, cancel)
    }
    fn download(&self, p: &Package, cancel: &Cancellation, report: &Report) -> Result<Package> {
        download_from(&client()?, DOWNLOADS, &self.directory, p, cancel, report)
    }
}

#[cfg(test)]
mod tests;
