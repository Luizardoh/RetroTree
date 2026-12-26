//! Managed package storage. Only fixed, validated names are ever removed.
use crate::{archive, contracts::*, journal};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

const RECEIPT_SUFFIX: &str = ".managed.json";
const LOCK: &str = ".retrotree-packages.lock";
const PART_AGE: u64 = 24 * 60 * 60;
static SERIAL: AtomicU64 = AtomicU64::new(0);

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn version(p: &Package) -> Result<Version> {
    let v = Version::parse(&p.version).map_err(|e| e.to_string())?;
    if p.origin != Origin::Local {
        return Err("Paquete no local".into());
    }
    Ok(v)
}
fn side(name: &str) -> String {
    format!("{name}.sha256")
}
fn receipt(name: &str) -> String {
    format!("{name}{RECEIPT_SUFFIX}")
}
fn regular(f: &File) -> Result<()> {
    let m = f.metadata().map_err(|e| e.to_string())?;
    if !m.is_file() {
        return Err("Archivo no regular".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if m.nlink() != 1 {
            return Err("Enlace duro no permitido".into());
        }
    }
    Ok(())
}
fn safe_name(n: &str) -> Result<()> {
    if n.is_empty() || n == "." || n == ".." || n.contains(['/', '\\', '\0']) {
        return Err("Nombre de archivo inválido".into());
    }
    Ok(())
}

// Linux operations stay relative to the opened directory, with no symlink or mount traversal.
struct Area {
    path: PathBuf,
    #[cfg(target_os = "linux")]
    fd: rustix::fd::OwnedFd,
}
#[cfg(target_os = "linux")]
const RESOLVE: rustix::fs::ResolveFlags = rustix::fs::ResolveFlags::BENEATH
    .union(rustix::fs::ResolveFlags::NO_SYMLINKS)
    .union(rustix::fs::ResolveFlags::NO_XDEV);
#[cfg(any(target_os = "linux", test))]
fn require_space(available: u64, needed: u64) -> Result<()> {
    if available < needed {
        Err(format!(
            "Espacio insuficiente para el paquete: {needed} bytes necesarios, {available} disponibles"
        ))
    } else {
        Ok(())
    }
}
impl Area {
    #[cfg(target_os = "linux")]
    fn check_space(&self, needed: u64) -> Result<()> {
        let stat = rustix::fs::fstatvfs(&self.fd)
            .map_err(|e| format!("No se pudo comprobar el espacio: {e}"))?;
        require_space(stat.f_bavail.saturating_mul(stat.f_frsize), needed)
    }
    #[cfg(not(target_os = "linux"))]
    fn check_space(&self, _needed: u64) -> Result<()> {
        Ok(())
    }
    fn open(base: &Path, create: bool) -> Result<Option<Self>> {
        let path = base.join("packages");
        #[cfg(target_os = "linux")]
        {
            use rustix::fs::{self as fs, CWD, Mode, OFlags, ResolveFlags};
            let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
            let parent = fs::openat2(CWD, base, flags, Mode::empty(), ResolveFlags::NO_SYMLINKS)
                .map_err(|e| e.to_string())?;
            if create {
                match fs::mkdirat(&parent, "packages", Mode::from_raw_mode(0o700)) {
                    Ok(()) => fs::fsync(&parent).map_err(|e| e.to_string())?,
                    Err(rustix::io::Errno::EXIST) => {}
                    Err(e) => return Err(e.to_string()),
                }
            }
            let fd = match fs::openat2(&parent, "packages", flags, Mode::empty(), RESOLVE) {
                Ok(fd) => fd,
                Err(rustix::io::Errno::NOENT) if !create => return Ok(None),
                Err(e) => return Err(e.to_string()),
            };
            Ok(Some(Self { path, fd }))
        }
        #[cfg(not(target_os = "linux"))]
        {
            fn directory(p: &Path) -> Result<bool> {
                match std::fs::symlink_metadata(p) {
                    Ok(m) => {
                        #[cfg(windows)]
                        {
                            use std::os::windows::fs::MetadataExt;
                            if m.file_attributes() & 0x400 != 0 {
                                return Err("Punto de reanálisis no permitido".into());
                            }
                        }
                        if !m.is_dir() || m.file_type().is_symlink() {
                            return Err("Directorio inseguro".into());
                        }
                        Ok(true)
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
                    Err(e) => Err(e.to_string()),
                }
            }
            if !directory(base)? {
                return Err("Directorio del gestor inexistente".into());
            }
            if create && !directory(&path)? {
                match std::fs::create_dir(&path) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(e) => return Err(e.to_string()),
                }
            }
            if !directory(&path)? {
                return Ok(None);
            }
            Ok(Some(Self { path }))
        }
    }
    fn open_file(&self, name: &str, mode: u8) -> Result<Option<File>> {
        safe_name(name)?;
        #[cfg(target_os = "linux")]
        {
            use rustix::fs::{self as fs, Mode, OFlags};
            let flags = match mode {
                0 => OFlags::RDONLY,
                1 => OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL,
                _ => OFlags::RDWR | OFlags::CREATE,
            } | OFlags::NOFOLLOW
                | OFlags::CLOEXEC
                | OFlags::NONBLOCK;
            match fs::openat2(
                &self.fd,
                name,
                flags,
                Mode::from_raw_mode(if mode == 0 { 0 } else { 0o600 }),
                RESOLVE,
            ) {
                Ok(fd) => {
                    let f = File::from(fd);
                    regular(&f)?;
                    Ok(Some(f))
                }
                Err(rustix::io::Errno::NOENT) if mode == 0 => Ok(None),
                Err(e) => Err(e.to_string()),
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let path = self.path.join(name);
            match std::fs::symlink_metadata(&path) {
                Ok(m) => {
                    #[cfg(windows)]
                    {
                        use std::os::windows::fs::MetadataExt;
                        if m.file_attributes() & 0x400 != 0 {
                            return Err("Punto de reanálisis no permitido".into());
                        }
                    }
                    if !m.is_file() || m.file_type().is_symlink() {
                        return Err("Archivo inseguro".into());
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound && mode == 0 => return Ok(None),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.to_string()),
            }
            let mut opts = std::fs::OpenOptions::new();
            match mode {
                0 => {
                    opts.read(true);
                }
                1 => {
                    opts.write(true).create_new(true);
                }
                _ => {
                    opts.read(true).write(true).create(true);
                }
            }
            let f = opts.open(path).map_err(|e| e.to_string())?;
            regular(&f)?;
            Ok(Some(f))
        }
    }
    fn read(&self, name: &str, limit: u64) -> Result<Option<Vec<u8>>> {
        let Some(f) = self.open_file(name, 0)? else {
            return Ok(None);
        };
        if f.metadata().map_err(|e| e.to_string())?.len() > limit {
            return Err("Archivo demasiado grande".into());
        }
        let mut bytes = Vec::new();
        f.take(limit + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() as u64 > limit {
            return Err("Archivo demasiado grande".into());
        }
        Ok(Some(bytes))
    }
    fn create(&self, name: &str, data: &[u8]) -> Result<()> {
        let mut f = self.open_file(name, 1)?.ok_or("No se pudo crear archivo")?;
        let result = f.write_all(data).and_then(|_| f.sync_all());
        drop(f);
        if let Err(e) = result {
            let _ = self.remove(name);
            return Err(e.to_string());
        }
        #[cfg(target_os = "linux")]
        rustix::fs::fsync(&self.fd).map_err(|e| e.to_string())?;
        Ok(())
    }
    fn remove(&self, name: &str) -> Result<()> {
        safe_name(name)?;
        #[cfg(target_os = "linux")]
        {
            use rustix::fs::{AtFlags, fsync, unlinkat};
            unlinkat(&self.fd, name, AtFlags::empty()).map_err(|e| e.to_string())?;
            fsync(&self.fd).map_err(|e| e.to_string())
        }
        #[cfg(not(target_os = "linux"))]
        {
            std::fs::remove_file(self.path.join(name)).map_err(|e| e.to_string())
        }
    }
    fn names(&self) -> Result<Vec<String>> {
        std::fs::read_dir(&self.path)
            .map_err(|e| e.to_string())?
            .map(|e| {
                e.map(|v| v.file_name().to_string_lossy().into_owned())
                    .map_err(|e| e.to_string())
            })
            .collect()
    }
    fn lock(&self) -> Result<Arc<File>> {
        let f = self.open_file(LOCK, 2)?.ok_or("Bloqueo ausente")?;
        f.try_lock()
            .map_err(|_| "Los paquetes están en uso por otra operación".to_owned())?;
        Ok(Arc::new(f))
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ownership {
    format: u32,
    sha256: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PartialOwner {
    format: u32,
    name: String,
    created: u64,
}

pub struct Store {
    base: PathBuf,
}
pub struct Download {
    pub checksum: Vec<u8>,
    pub input: Box<dyn Read>,
    pub total: Option<u64>,
}
impl Store {
    pub fn new(base: &Path) -> Self {
        Self {
            base: base.to_owned(),
        }
    }
    fn area(&self, create: bool) -> Result<Option<Area>> {
        Area::open(&self.base, create)
    }
    fn name(&self, p: &Package) -> Result<String> {
        let name = archive::package_name(&version(p)?);
        if self.base.join("packages").join(&name).to_string_lossy() != p.id {
            return Err("Paquete fuera del directorio autorizado".into());
        }
        Ok(name)
    }
    fn pair(&self, a: &Area, name: &str) -> Result<(Vec<u8>, Vec<u8>)> {
        let data = a
            .read(name, archive::MAX_COMPRESSED)?
            .ok_or("Paquete ausente")?;
        let checksum = a.read(&side(name), 1024)?.ok_or("Checksum ausente")?;
        Ok((data, checksum))
    }
    fn owned(&self, a: &Area, name: &str, data: &[u8]) -> Result<bool> {
        let Some(bytes) = a.read(&receipt(name), 1024)? else {
            return Ok(false);
        };
        let r: Ownership = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if r.format != 1 || r.sha256 != journal::digest(data) {
            return Err("Registro de propiedad inválido".into());
        }
        Ok(true)
    }
    pub fn verify(&self, p: &Package, c: &Cancellation, r: &Report) -> Result<VerifiedPackage> {
        let name = self.name(p)?;
        let a = self.area(false)?.ok_or("Directorio de paquetes ausente")?;
        let lease = a.lock()?;
        let (data, checksum) = self.pair(&a, &name)?;
        c.check()?;
        let mut verified = archive::verify_bytes(&name, &data, &checksum, p, c, r)?;
        verified._lease = Some(lease);
        Ok(verified)
    }
    /// Hold the store lock across reuse, network access and publication.
    pub fn fetch(
        &self,
        v: &Version,
        c: &Cancellation,
        r: &Report,
        download: impl FnOnce() -> Result<Download>,
    ) -> Result<Package> {
        let a = self.area(true)?.ok_or("Directorio ausente")?;
        let _lock = a.lock()?;
        let name = archive::package_name(v);
        if a.open_file(&name, 0)?.is_some() {
            let p = self.package(v);
            let (data, checksum) = self.pair(&a, &name)?;
            archive::verify_bytes(&name, &data, &checksum, &p, c, r)?;
            return Ok(p);
        }
        for auxiliary in [side(&name), receipt(&name)] {
            if a.open_file(&auxiliary, 0)?.is_some() {
                return Err("Auxiliar existente sin paquete. Revíselo manualmente".into());
            }
        }
        c.check()?;
        let response = download()?;
        self.ingest(&a, v, response, c, r)
    }
    fn package(&self, v: &Version) -> Package {
        Package {
            id: self
                .base
                .join("packages")
                .join(archive::package_name(v))
                .to_string_lossy()
                .into_owned(),
            version: v.to_string(),
            origin: Origin::Local,
        }
    }
    pub fn inventory(&self, c: &Cancellation, r: &Report) -> Result<LocalInventory> {
        let Some(a) = self.area(false)? else {
            return Ok(LocalInventory::default());
        };
        let _lock = a.lock()?;
        let mut out = LocalInventory::default();
        for name in a.names()? {
            c.check()?;
            if let Some(v) = archive::version_from_name(&name) {
                let p = self.package(&v);
                let size = a
                    .open_file(&name, 0)?
                    .ok_or("Paquete desaparecido")?
                    .metadata()
                    .map_err(|e| e.to_string())?
                    .len();
                let mut managed = false;
                let valid = (|| {
                    let (data, checksum) = self.pair(&a, &name)?;
                    managed = self.owned(&a, &name, &data)?;
                    archive::verify_bytes(&name, &data, &checksum, &p, c, r).map(|_| ())
                })();
                out.total_bytes = out.total_bytes.saturating_add(size);
                for extra in [side(&name), receipt(&name)] {
                    if let Some(f) = a.open_file(&extra, 0)? {
                        out.total_bytes = out
                            .total_bytes
                            .saturating_add(f.metadata().map_err(|e| e.to_string())?.len());
                    }
                }
                out.entries.push(LocalEntry {
                    package: p,
                    size,
                    valid,
                    managed,
                });
            } else if let Some(owner) = self.partial(&a, &name)? {
                if let Some(f) = a.open_file(&owner.name, 0)? {
                    out.total_bytes = out
                        .total_bytes
                        .saturating_add(f.metadata().map_err(|e| e.to_string())?.len());
                }
                out.total_bytes = out.total_bytes.saturating_add(
                    a.open_file(&name, 0)?
                        .map_or(0, |f| f.metadata().map_or(0, |m| m.len())),
                );
                if owner.created <= now() && now() - owner.created >= PART_AGE {
                    out.abandoned += 1;
                }
            }
        }
        out.entries.sort_by(|a, b| {
            Version::parse(&b.package.version)
                .unwrap()
                .cmp_precedence(&Version::parse(&a.package.version).unwrap())
        });
        Ok(out)
    }
    pub fn register(&self, p: &Package) -> Result<()> {
        let name = self.name(p)?;
        let a = self.area(false)?.ok_or("Directorio ausente")?;
        let _lock = a.lock()?;
        let (data, checksum) = self.pair(&a, &name)?;
        archive::verify_bytes(
            &name,
            &data,
            &checksum,
            p,
            &Cancellation::default(),
            &|_| {},
        )?;
        if self.owned(&a, &name, &data)? {
            return Ok(());
        }
        a.create(
            &receipt(&name),
            &serde_json::to_vec(&Ownership {
                format: 1,
                sha256: journal::digest(&data),
            })
            .map_err(|e| e.to_string())?,
        )
    }
    fn remove_owned(&self, a: &Area, name: &str) -> Result<()> {
        // Windows is a development platform. Fail closed for real deletions until its backend is validated.
        if !cfg!(any(target_os = "linux", test)) {
            return Err("Eliminación no validada en esta plataforma".into());
        }
        let (data, checksum) = self.pair(a, name)?;
        if !self.owned(a, name, &data)? {
            return Err("Paquete no administrado".into());
        }
        let text = std::str::from_utf8(&checksum).map_err(|e| e.to_string())?;
        let mut fields = text.split_whitespace();
        if !fields
            .next()
            .is_some_and(|hash| hash.eq_ignore_ascii_case(&journal::digest(&data)))
            || fields.next() != Some(name)
            || fields.next().is_some()
        {
            return Err("Checksum auxiliar modificado".into());
        }
        // Remove the receipt last. A partial failure never authorizes deleting unrelated files.
        a.remove(name)?;
        a.remove(&side(name))?;
        a.remove(&receipt(name))
    }
    pub fn delete(&self, p: &Package, check: impl FnOnce() -> Result<()>) -> Result<()> {
        let name = self.name(p)?;
        let a = self.area(false)?.ok_or("Directorio ausente")?;
        let _lock = a.lock()?;
        check()?;
        self.remove_owned(&a, &name)
    }
    pub fn retain(
        &self,
        policy: Retention,
        installed: &str,
        check: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        if policy == Retention::All {
            return Ok(());
        }
        let installed = Version::parse(installed).map_err(|e| e.to_string())?;
        let Some(a) = self.area(false)? else {
            return Ok(());
        };
        let _lock = a.lock()?;
        check()?;
        let mut valid = Vec::new();
        for name in a.names()? {
            if let Some(v) = archive::version_from_name(&name) {
                let p = self.package(&v);
                let Ok((data, checksum)) = self.pair(&a, &name) else {
                    continue;
                };
                let managed = self.owned(&a, &name, &data).unwrap_or(false);
                if archive::verify_bytes(
                    &name,
                    &data,
                    &checksum,
                    &p,
                    &Cancellation::default(),
                    &|_| {},
                )
                .is_ok()
                {
                    valid.push((v, name, managed));
                }
            }
        }
        valid.sort_by(|a, b| b.0.cmp_precedence(&a.0).then_with(|| b.1.cmp(&a.1)));
        for (i, (v, name, managed)) in valid.iter().enumerate() {
            let keep = match policy {
                Retention::All => true,
                Retention::TwoNewest => i < 2,
                Retention::Installed => v == &installed,
                Retention::DeleteAfterInstall => v != &installed,
            };
            if !keep && *managed {
                self.remove_owned(&a, name)?;
            }
        }
        Ok(())
    }
    fn partial(&self, a: &Area, name: &str) -> Result<Option<PartialOwner>> {
        let Some(stem) = name.strip_suffix(".owner.json") else {
            return Ok(None);
        };
        if !stem.starts_with(".retrotree-download-") || !stem.ends_with(".part") {
            return Ok(None);
        }
        let Some(bytes) = a.read(name, 1024)? else {
            return Ok(None);
        };
        let Ok(r) = serde_json::from_slice::<PartialOwner>(&bytes) else {
            return Ok(None);
        };
        if r.format != 1 || r.name != stem {
            return Ok(None);
        }
        let Some(parts) = stem
            .strip_prefix(".retrotree-download-")
            .and_then(|s| s.strip_suffix(".part"))
        else {
            return Ok(None);
        };
        let numbers: Vec<_> = parts.split('-').collect();
        if numbers.len() != 3
            || numbers.iter().any(|n| n.parse::<u64>().is_err())
            || numbers[0].parse::<u64>().ok() != Some(r.created)
        {
            return Ok(None);
        }
        Ok(Some(r))
    }
    pub fn clean_partials(&self) -> Result<usize> {
        if !cfg!(any(target_os = "linux", test)) {
            return Err("Limpieza no validada en esta plataforma".into());
        }
        let Some(a) = self.area(false)? else {
            return Ok(0);
        };
        let _lock = a.lock()?;
        let mut n = 0;
        for name in a.names()? {
            if let Some(r) = self.partial(&a, &name)?
                && now().saturating_sub(r.created) >= PART_AGE
                && r.created <= now()
            {
                if a.open_file(&r.name, 0)?.is_some() {
                    a.remove(&r.name)?;
                }
                a.remove(&name)?;
                n += 1;
            }
        }
        Ok(n)
    }
    /// Stream into an owned temporary file. The store lock protects it from cleanup.
    fn ingest(
        &self,
        a: &Area,
        v: &Version,
        response: Download,
        c: &Cancellation,
        report: &Report,
    ) -> Result<Package> {
        let Download {
            checksum,
            mut input,
            total,
        } = response;
        if total.is_some_and(|n| n > archive::MAX_COMPRESSED) {
            return Err("Descarga demasiado grande".into());
        }
        // The temporary stream and the published package coexist on this volume.
        const MARGIN: u64 = 1024 * 1024;
        a.check_space(total.unwrap_or(0).saturating_mul(2).saturating_add(MARGIN))?;
        let name = archive::package_name(v);
        let p = self.package(v);
        let created = now();
        let part = format!(
            ".retrotree-download-{}-{}-{}.part",
            created,
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        );
        let owner = format!("{part}.owner.json");
        let marker = PartialOwner {
            format: 1,
            name: part.clone(),
            created,
        };
        a.create(
            &owner,
            &serde_json::to_vec(&marker).map_err(|e| e.to_string())?,
        )?;
        let mut created_part = false;
        let result = (|| {
            let mut f = a.open_file(&part, 1)?.ok_or("Temporal ausente")?;
            created_part = true;
            let mut count = 0u64;
            report(Progress {
                stage: Stage::Downloading,
                bytes: 0,
                total,
            });
            let mut buf = [0u8; 32768];
            loop {
                c.check()?;
                let n = input.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                let previous = count;
                count += n as u64;
                if previous / MARGIN != count / MARGIN {
                    let remaining = total.map_or(count.saturating_add(MARGIN), |size| {
                        size.saturating_mul(2).saturating_sub(count)
                    });
                    a.check_space(remaining.saturating_add(MARGIN))?;
                }
                if count > archive::MAX_COMPRESSED {
                    return Err("Descarga demasiado grande".into());
                }
                f.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                report(Progress {
                    stage: Stage::Downloading,
                    bytes: count,
                    total,
                });
            }
            if total.is_some_and(|n| n != count) {
                return Err("Descarga incompleta".into());
            }
            f.sync_all().map_err(|e| e.to_string())?;
            drop(f);
            let data = a
                .read(&part, archive::MAX_COMPRESSED)?
                .ok_or("Temporal ausente")?;
            archive::verify_bytes(&name, &data, &checksum, &p, c, report)?;
            // Exclusive creation never overwrites an existing package or auxiliary file.
            a.create(&name, &data)?;
            a.create(
                &side(&name),
                format!("{}  {name}\n", journal::digest(&data)).as_bytes(),
            )?;
            a.create(
                &receipt(&name),
                &serde_json::to_vec(&Ownership {
                    format: 1,
                    sha256: journal::digest(&data),
                })
                .map_err(|e| e.to_string())?,
            )?;
            Ok(p)
        })();
        // Only remove our temporary files, while holding the store lock.
        if created_part {
            let _ = a.remove(&part);
        }
        let _ = a.remove(&owner);
        result
    }
}

#[cfg(test)]
pub(crate) mod tests;
