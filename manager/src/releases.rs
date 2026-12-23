//! GitHub Releases adapter. Network is accessed only on an explicit request.
use crate::{
    archive,
    contracts::*,
    local_packages::{Download, Store},
};
use reqwest::blocking::Client;
use semver::Version;
use serde::Deserialize;
use std::{io::Read, path::PathBuf, time::Duration};

const API: &str = "https://api.github.com/repos/Luizardoh/RetroTree/releases?per_page=100";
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
impl Github {
    fn client(&self) -> Result<Client> {
        Client::builder()
            .https_only(true)
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(180))
            .redirect(reqwest::redirect::Policy::limited(5))
            .user_agent("RetroTree-Manager")
            .build()
            .map_err(|e| e.to_string())
    }
    fn url(version: &Version, name: &str) -> String {
        format!("https://github.com/Luizardoh/RetroTree/releases/download/v{version}/{name}")
    }
    fn response(client: &Client, url: &str) -> Result<reqwest::blocking::Response> {
        client
            .get(url)
            .send()
            .and_then(|r| r.error_for_status())
            .map_err(|e| format!("GitHub: {e}"))
    }
}
fn read_response(
    mut response: impl Read,
    max: u64,
    cancel: &Cancellation,
    report: &Report,
    total: Option<u64>,
) -> Result<Vec<u8>> {
    if total.is_some_and(|n| n > max) {
        return Err("Descarga demasiado grande".into());
    }
    let mut out = Vec::new();
    let mut buf = [0u8; 32768];
    loop {
        cancel.check()?;
        let n = response.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        if out.len() as u64 + n as u64 > max {
            return Err("Descarga demasiado grande".into());
        }
        out.extend_from_slice(&buf[..n]);
        report(Progress {
            stage: Stage::Downloading,
            bytes: out.len() as u64,
            total,
        });
    }
    if total.is_some_and(|n| n != out.len() as u64) {
        return Err("Descarga incompleta".into());
    }
    Ok(out)
}
fn candidates(releases: Vec<Release>, channel: &Channel) -> Vec<Package> {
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
impl Releases for Github {
    fn list(&self, channel: &Channel, cancel: &Cancellation) -> Result<Vec<Package>> {
        cancel.check()?;
        let response = Self::response(&self.client()?, API)?;
        let total = response.content_length();
        let bytes = read_response(response, 8 * 1024 * 1024, cancel, &|_| {}, total)?;
        let releases: Vec<Release> = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        Ok(candidates(releases, channel))
    }
    fn download(&self, p: &Package, cancel: &Cancellation, report: &Report) -> Result<Package> {
        let version = Version::parse(&p.version).map_err(|e| e.to_string())?;
        if p.origin != Origin::Release || p.id != version.to_string() {
            return Err("Release inválida".into());
        }
        Store::new(&self.directory).fetch(&version, cancel, report, || {
            let client = self.client()?;
            let name = archive::package_name(&version);
            let response =
                Self::response(&client, &Self::url(&version, &format!("{name}.sha256")))?;
            let checksum = read_response(response, 1024, cancel, &|_| {}, None)?;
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
            let response = Self::response(&client, &Self::url(&version, &name))?;
            let total = response.content_length();
            Ok(Download {
                checksum,
                input: Box::new(response),
                total,
            })
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filters_drafts_and_missing_assets() {
        let r:Vec<Release>=serde_json::from_str(r#"[{"tag_name":"v1.0.0","draft":false,"assets":[{"name":"retrotree-v1.0.0-rocknix-arm64.tar.gz"},{"name":"retrotree-v1.0.0-rocknix-arm64.tar.gz.sha256"}]},{"tag_name":"v2.0.0","draft":true,"assets":[]}]"#).unwrap();
        assert_eq!(candidates(r, &Channel::Stable).len(), 1);
    }
    #[test]
    fn interrupted_and_oversized_responses() {
        let c = Cancellation::default();
        assert!(read_response(&b"abc"[..], 2, &c, &|_| {}, None).is_err());
        assert!(read_response(&b"abc"[..], 4, &c, &|_| {}, Some(4)).is_err());
        c.cancel();
        assert!(read_response(&b"abc"[..], 4, &c, &|_| {}, None).is_err());
    }
}
