//! Bounded TAR.GZ reader. Archive paths are never used as filesystem destinations.
use crate::{contracts::*, validation};
use flate2::read::MultiGzDecoder;
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

pub const MAX_COMPRESSED: u64 = 128 * 1024 * 1024;
const MAX_EXPANDED: u64 = 160 * 1024 * 1024;
const MAX_BINARY: u64 = 128 * 1024 * 1024;
const LAUNCHER: &[u8] = include_bytes!("../../packaging/rocknix/RetroTree.sh");
const AUTOSTART: &[u8] = include_bytes!("../../packaging/rocknix/090-retrotree");

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format_version: u32,
    version: Version,
    platform: String,
    architecture: String,
    compatibility: Compatibility,
    files: Vec<FileRecord>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Compatibility {
    integration: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileRecord {
    path: String,
    size: u64,
    sha256: String,
}

pub fn package_name(version: &Version) -> String {
    format!("retrotree-v{version}-rocknix-arm64.tar.gz")
}
pub fn version_from_name(name: &str) -> Option<Version> {
    let v = name
        .strip_prefix("retrotree-v")?
        .strip_suffix("-rocknix-arm64.tar.gz")?;
    let parsed = Version::parse(v).ok()?;
    (package_name(&parsed) == name).then_some(parsed)
}

fn read_bounded(reader: impl Read, limit: u64, cancel: &Cancellation) -> Result<Vec<u8>> {
    let mut reader = reader.take(limit + 1);
    let mut out = Vec::new();
    let mut buf = [0u8; 32 * 1024];
    loop {
        cancel.check()?;
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n]);
        if out.len() as u64 > limit {
            return Err("Límite de tamaño excedido".into());
        }
    }
    Ok(out)
}

pub fn checksum_sidecar(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".sha256");
    PathBuf::from(name)
}
pub fn verify_file(
    path: &Path,
    package: &Package,
    cancel: &Cancellation,
    report: &Report,
) -> Result<VerifiedPackage> {
    let meta = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > MAX_COMPRESSED {
        return Err("Paquete no regular o demasiado grande".into());
    }
    let side = checksum_sidecar(path);
    let sm = std::fs::symlink_metadata(&side).map_err(|e| format!("Falta checksum: {e}"))?;
    if !sm.is_file() || sm.file_type().is_symlink() {
        return Err("Checksum no regular".into());
    }
    let checksum = read_bounded(File::open(side).map_err(|e| e.to_string())?, 1024, cancel)?;
    let compressed = read_bounded(
        File::open(path).map_err(|e| e.to_string())?,
        MAX_COMPRESSED,
        cancel,
    )?;
    verify_bytes(
        path.file_name()
            .and_then(|n| n.to_str())
            .ok_or("Nombre inválido")?,
        &compressed,
        &checksum,
        package,
        cancel,
        report,
    )
}

/// Verify immutable bytes obtained from the package store.
pub fn verify_bytes(
    filename: &str,
    compressed: &[u8],
    checksum: &[u8],
    package: &Package,
    cancel: &Cancellation,
    report: &Report,
) -> Result<VerifiedPackage> {
    let checksum = std::str::from_utf8(checksum).map_err(|e| e.to_string())?;
    let mut fields = checksum.split_whitespace();
    let digest = fields.next().ok_or("Checksum vacío")?;
    if fields.next() != Some(filename) || fields.next().is_some() {
        return Err("Checksum de otro archivo".into());
    }
    let version = version_from_name(filename).ok_or("Nombre de paquete inválido")?;
    if version.to_string() != package.version {
        return Err("Versión de paquete inconsistente".into());
    }
    report(Progress {
        stage: Stage::Verifying,
        bytes: 0,
        total: None,
    });
    validation::verify_sha256(compressed, digest, MAX_COMPRESSED)?;
    report(Progress {
        stage: Stage::Extracting,
        bytes: 0,
        total: None,
    });
    let mut decoded = MultiGzDecoder::new(compressed).take(MAX_EXPANDED + 1);
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    {
        let mut archive = tar::Archive::new(&mut decoded);
        for entry in archive.entries().map_err(|e| e.to_string())?.raw(true) {
            cancel.check()?;
            let entry = entry.map_err(|e| e.to_string())?;
            if !entry.header().entry_type().is_file() {
                return Err("Entrada TAR no regular".into());
            }
            let name = entry.path_bytes();
            let name = std::str::from_utf8(&name)
                .map_err(|e| e.to_string())?
                .to_owned();
            let limit = match name.as_str() {
                "manifest.json" => 64 * 1024,
                "retrotree" => MAX_BINARY,
                "RetroTree.sh" | "090-retrotree" => 64 * 1024,
                _ => return Err("Ruta TAR no permitida".into()),
            };
            if files.len() >= 4 || files.iter().any(|(n, _)| n == &name) {
                return Err("Entrada TAR duplicada".into());
            }
            if entry.size() > limit {
                return Err("Entrada TAR demasiado grande".into());
            }
            files.push((name, read_bounded(entry, limit, cancel)?));
        }
    }
    // TAR padding may contain zero blocks only. Reject hidden appended entries.
    let mut padding = [0u8; 8192];
    loop {
        cancel.check()?;
        let n = decoded.read(&mut padding).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        if padding[..n].iter().any(|b| *b != 0) {
            return Err("Contenido inesperado tras el TAR".into());
        }
    }
    if decoded.limit() == 0 {
        return Err("Archivo descomprimido demasiado grande".into());
    }
    let get = |name: &str| -> Result<&[u8]> {
        files
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_slice())
            .ok_or_else(|| format!("Falta {name}"))
    };
    let manifest: Manifest =
        serde_json::from_slice(get("manifest.json")?).map_err(|e| e.to_string())?;
    if manifest.format_version != 1
        || manifest.version != version
        || manifest.platform != "rocknix"
        || manifest.architecture != "aarch64"
        || manifest.compatibility.integration != "rocknix-autostart-v1"
        || manifest.files.len() != 3
    {
        return Err("Manifiesto incompatible".into());
    }
    let mut seen = HashSet::new();
    for record in &manifest.files {
        if !matches!(
            record.path.as_str(),
            "retrotree" | "RetroTree.sh" | "090-retrotree"
        ) || !seen.insert(&record.path)
        {
            return Err("Lista de archivos inválida".into());
        }
        let bytes = get(&record.path)?;
        if bytes.len() as u64 != record.size
            || format!("{:x}", Sha256::digest(bytes)) != record.sha256
        {
            return Err("Hash o tamaño de componente incorrecto".into());
        }
    }
    let binary = get("retrotree")?;
    if binary.len() < 64
        || &binary[..4] != b"\x7fELF"
        || binary[4] != 2
        || binary[5] != 1
        || u16::from_le_bytes([binary[18], binary[19]]) != 183
    {
        return Err("El ejecutable no es ELF AArch64".into());
    }
    if get("RetroTree.sh")? != LAUNCHER || get("090-retrotree")? != AUTOSTART {
        return Err("Lanzadores no reconocidos por esta versión del gestor".into());
    }
    let components = vec![
        (Component::Executable, binary.to_vec()),
        (Component::Launcher, LAUNCHER.to_vec()),
        (Component::Autostart, AUTOSTART.to_vec()),
        (Component::ToolsLauncher, LAUNCHER.to_vec()),
    ];
    Ok(VerifiedPackage {
        package: package.clone(),
        components,
        _lease: None,
    })
}

/// Only regular files immediately in packages are candidates; verification is separate.
pub fn discover(dir: &Path, channel: &Channel) -> Result<Vec<Package>> {
    let mut packages = Vec::new();
    match std::fs::symlink_metadata(dir) {
        Ok(m) if m.is_dir() && !m.file_type().is_symlink() => {}
        Ok(_) => return Err("Directorio de paquetes no seguro".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(packages),
        Err(e) => return Err(e.to_string()),
    }
    for item in std::fs::read_dir(dir).map_err(|e| e.to_string())? {
        let item = item.map_err(|e| e.to_string())?;
        if !item.file_type().map_err(|e| e.to_string())?.is_file() {
            continue;
        }
        let name = item.file_name();
        let Some(version) = name.to_str().and_then(version_from_name) else {
            continue;
        };
        if validation::permitted(&version, channel) {
            packages.push(Package {
                id: item.path().to_string_lossy().into_owned(),
                version: version.to_string(),
                origin: Origin::Local,
            });
        }
    }
    Ok(packages)
}
