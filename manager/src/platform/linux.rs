use super::Rocknix;
use crate::{
    contracts::*,
    journal::{self, Part, Slot, Store},
    planning::{self, Change, FileState},
};
use rustix::{
    fd::OwnedFd,
    fs::{self as rfs, AtFlags, Mode, OFlags, ResolveFlags},
};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{self, Read, Write},
    os::unix::fs::MetadataExt,
    sync::atomic::{AtomicU64, Ordering},
};

const DIR: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);
const RESOLVE: ResolveFlags = ResolveFlags::BENEATH
    .union(ResolveFlags::NO_SYMLINKS)
    .union(ResolveFlags::NO_XDEV);
const MAX: u64 = 128 * 1024 * 1024;
static SERIAL: AtomicU64 = AtomicU64::new(0);

struct Disk {
    root: OwnedFd,
}
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
impl Disk {
    fn open() -> Result<Self> {
        if !cfg!(target_arch = "aarch64") {
            return Err("Se requiere ARM64".into());
        }
        let release = std::fs::read_to_string("/etc/os-release")
            .map_err(err)?
            .to_lowercase();
        let supported = release.lines().any(|s| {
            matches!(
                s.trim(),
                "id=rocknix" | "id=\"rocknix\"" | "id=aurknix" | "id=\"aurknix\""
            )
        });
        if !supported {
            return Err("Firmware ROCKNIX/AURKNIX no identificado".into());
        }
        let storage = rfs::open("/storage", DIR, Mode::empty()).map_err(err)?;
        let root = rfs::openat2(&storage, ".config", DIR, Mode::empty(), RESOLVE).map_err(err)?;
        // Require the firmware's existing integration directories.
        for name in ["autostart", "modules"] {
            rfs::openat2(&root, name, DIR, Mode::empty(), RESOLVE).map_err(err)?;
        }
        Ok(Self { root })
    }
    fn dir(&self, name: &str, create: bool) -> io::Result<Option<OwnedFd>> {
        match rfs::openat2(&self.root, name, DIR, Mode::empty(), RESOLVE) {
            Ok(fd) => Ok(Some(fd)),
            Err(rustix::io::Errno::NOENT) if !create => Ok(None),
            Err(rustix::io::Errno::NOENT) => {
                match rfs::mkdirat(&self.root, name, Mode::from_raw_mode(0o755)) {
                    Ok(()) | Err(rustix::io::Errno::EXIST) => {}
                    Err(e) => return Err(e.into()),
                }
                rfs::fsync(&self.root)?;
                Ok(Some(rfs::openat2(
                    &self.root,
                    name,
                    DIR,
                    Mode::empty(),
                    RESOLVE,
                )?))
            }
            Err(e) => Err(e.into()),
        }
    }
    fn location(slot: Slot) -> io::Result<(&'static str, String)> {
        Ok(match slot {
            Slot::Part(Part::Executable) => ("retrotree", "retrotree".into()),
            Slot::Part(Part::Launcher) => ("retrotree", "RetroTree.sh".into()),
            Slot::Part(Part::Autostart) => ("autostart", "090-retrotree".into()),
            Slot::Part(Part::ToolsLauncher) => ("modules", "RetroTree.sh".into()),
            Slot::Part(Part::Receipt) => (".retrotree-manager", "installed.json".into()),
            Slot::Journal => (".retrotree-manager", "journal.json".into()),
            Slot::Backup(i) if i < 5 => (".retrotree-manager", format!("backup-{i}")),
            _ => return Err(io::Error::other("Slot inválido")),
        })
    }
    fn lock(&self) -> Result<File> {
        let dir = self
            .dir(".retrotree-manager", true)
            .map_err(err)?
            .ok_or("Directorio ausente")?;
        let fd = rfs::openat2(
            &dir,
            "lock",
            OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
            Mode::from_raw_mode(0o600),
            RESOLVE,
        )
        .map_err(err)?;
        let file = File::from(fd);
        if !file.metadata().map_err(err)?.is_file() {
            return Err("Bloqueo inválido".into());
        }
        file.try_lock().map_err(err)?;
        Ok(file)
    }
    fn check_space(&self, needed: u64) -> Result<()> {
        let s = rfs::fstatvfs(&self.root).map_err(err)?;
        let available = s.f_bavail.saturating_mul(s.f_frsize);
        if available < needed {
            return Err("Espacio disponible insuficiente".into());
        }
        Ok(())
    }
}
impl Store for Disk {
    fn read(&self, slot: Slot) -> Result<Option<Vec<u8>>> {
        let (dir, name) = Self::location(slot).map_err(err)?;
        let Some(dir) = self.dir(dir, false).map_err(err)? else {
            return Ok(None);
        };
        let fd = match rfs::openat2(
            &dir,
            name.as_str(),
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
            Mode::empty(),
            RESOLVE,
        ) {
            Ok(fd) => fd,
            Err(rustix::io::Errno::NOENT) => return Ok(None),
            Err(e) => return Err(err(e)),
        };
        let f = File::from(fd);
        let m = f.metadata().map_err(err)?;
        if !m.is_file() || m.nlink() != 1 || m.len() > MAX {
            return Err("Archivo administrado inseguro".into());
        }
        let mut data = Vec::new();
        f.take(MAX + 1).read_to_end(&mut data).map_err(err)?;
        if data.len() as u64 > MAX {
            return Err("Archivo demasiado grande".into());
        }
        Ok(Some(data))
    }
    fn write(&self, slot: Slot, data: &[u8]) -> Result<()> {
        if data.len() as u64 > MAX {
            return Err("Archivo demasiado grande".into());
        }
        let (dir, name) = Self::location(slot).map_err(err)?;
        let fd = self
            .dir(dir, true)
            .map_err(err)?
            .ok_or("Directorio ausente")?;
        let temp = format!(
            ".retrotree-tmp-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        );
        let mode = match slot {
            Slot::Part(
                Part::Executable | Part::Launcher | Part::Autostart | Part::ToolsLauncher,
            ) => 0o755,
            _ => 0o600,
        };
        let handle = rfs::openat2(
            &fd,
            temp.as_str(),
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::from_raw_mode(0o600),
            RESOLVE,
        )
        .map_err(err)?;
        let result = (|| -> Result<()> {
            let mut f = File::from(handle);
            f.write_all(data).map_err(err)?;
            rfs::fchmod(&f, Mode::from_raw_mode(mode)).map_err(err)?;
            f.sync_all().map_err(err)?;
            rfs::renameat(&fd, temp.as_str(), &fd, name.as_str()).map_err(err)?;
            rfs::fsync(&fd).map_err(err)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = rfs::unlinkat(&fd, temp.as_str(), AtFlags::empty());
        }
        result
    }
    fn remove(&self, slot: Slot) -> Result<()> {
        let (dir, name) = Self::location(slot).map_err(err)?;
        let Some(fd) = self.dir(dir, false).map_err(err)? else {
            return Ok(());
        };
        match rfs::unlinkat(&fd, name.as_str(), AtFlags::empty()) {
            Ok(()) => rfs::fsync(&fd).map_err(err),
            Err(rustix::io::Errno::NOENT) => Ok(()),
            Err(e) => Err(err(e)),
        }
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    format: u32,
    version: String,
    hashes: Vec<String>,
}
fn snapshot(d: &Disk) -> Result<(Option<String>, [FileState; 5])> {
    let receipt = d.read(Slot::Part(Part::Receipt))?;
    let parsed = receipt
        .as_deref()
        .map(serde_json::from_slice::<Receipt>)
        .transpose()
        .map_err(|_| "Recibo inválido")?;
    if let Some(r) = parsed {
        if r.format != 1 || r.hashes.len() != 4 || semver::Version::parse(&r.version).is_err() {
            return Err("Recibo incompatible".into());
        }
        let mut states = [FileState::Missing; 5];
        for (i, p) in Part::ALL[..4].iter().enumerate() {
            states[i] = match d.read(Slot::Part(*p))? {
                None => FileState::Missing,
                Some(b) if journal::digest(&b) == r.hashes[i] => FileState::Owned,
                Some(_) => FileState::Modified,
            };
        }
        states[4] = FileState::Owned;
        return Ok((Some(r.version), states));
    }
    let mut states = [FileState::Missing; 5];
    let binary = d.read(Slot::Part(Part::Executable))?;
    let launcher = d.read(Slot::Part(Part::Launcher))?;
    let auto = d.read(Slot::Part(Part::Autostart))?;
    let tools = d.read(Slot::Part(Part::ToolsLauncher))?;
    let manual = binary.as_ref().is_some_and(|b| b.starts_with(b"\x7fELF"))
        && launcher.as_deref()
            == Some(include_bytes!("../../../packaging/rocknix/RetroTree.sh").as_slice())
        && auto.as_deref()
            == Some(include_bytes!("../../../packaging/rocknix/090-retrotree").as_slice())
        && (tools.is_none() || tools == launcher);
    for (i, bytes) in [binary, launcher, auto, tools].into_iter().enumerate() {
        if bytes.is_some() {
            states[i] = if manual {
                FileState::Manual
            } else {
                FileState::Foreign
            };
        }
    }
    Ok((None, states))
}
fn not_running(d: &Disk) -> Result<()> {
    let Some(dir) = d.dir("retrotree", false).map_err(err)? else {
        return Ok(());
    };
    let fd = match rfs::openat2(
        &dir,
        "retrotree",
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
        Mode::empty(),
        RESOLVE,
    ) {
        Ok(fd) => fd,
        Err(rustix::io::Errno::NOENT) => return Ok(()),
        Err(e) => return Err(err(e)),
    };
    let meta = File::from(fd).metadata().map_err(err)?;
    for entry in std::fs::read_dir("/proc").map_err(err)? {
        let entry = entry.map_err(err)?;
        if !entry
            .file_name()
            .to_string_lossy()
            .bytes()
            .all(|b| b.is_ascii_digit())
        {
            continue;
        }
        match std::fs::metadata(entry.path().join("exe")) {
            Ok(m) if m.dev() == meta.dev() && m.ino() == meta.ino() => {
                return Err("Cierre RetroTree antes de modificarlo".into());
            }
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("No se pudo comprobar procesos: {e}")),
        }
    }
    Ok(())
}
impl Installer for Rocknix {
    fn inspect(&self) -> Result<Installation> {
        let d = Disk::open()?;
        if journal::pending(&d)? {
            return Ok(Installation {
                present: true,
                version: None,
                managed: true,
                recovery_pending: true,
            });
        }
        let (version, states) = snapshot(&d)?;
        Ok(Installation {
            present: states.iter().any(|s| *s != FileState::Missing),
            version,
            managed: states[4] == FileState::Owned,
            recovery_pending: journal::pending(&d)?,
        })
    }
    fn preview(&self, op: Operation, pkg: Option<&VerifiedPackage>) -> Result<Preview> {
        let d = Disk::open()?;
        if op == Operation::Recover {
            if !journal::pending(&d)? {
                return Err("No hay recuperación pendiente".into());
            }
            return Ok(Preview {
                operation: op,
                revision: journal::revision(&d)?,
                description: vec!["Restaurar instalación anterior".into()],
            });
        }
        if journal::pending(&d)? {
            return Err("Recupere primero la operación pendiente".into());
        }
        let (version, mut states) = snapshot(&d)?;
        // A valid receipt identifies these fixed paths. Repair backs up damaged files.
        if op == Operation::Repair && version.is_some() {
            for s in &mut states {
                if *s == FileState::Modified {
                    *s = FileState::Owned;
                }
            }
        }
        let migrate = op == Operation::Reinstall && states.contains(&FileState::Manual);
        let candidate = pkg.map(|p| p.package().version.as_str());
        let changes = planning::plan(op, states, version.as_deref(), candidate, migrate)?;
        let mut description = vec![if migrate {
            "Migración manual explícita".into()
        } else {
            "Se conserva caché y configuración".into()
        }];
        description.extend(changes.iter().map(|c| match c {
            Change::Write(p) => format!("Escribir {}", planning::relative_path(*p)),
            Change::Remove(p) => format!("Retirar {}", planning::relative_path(*p)),
        }));
        Ok(Preview {
            operation: op,
            description,
            revision: journal::revision(&d)?,
        })
    }
    fn execute(&self, p: &Preview, pkg: Option<&VerifiedPackage>, report: &Report) -> Result<()> {
        let d = Disk::open()?;
        let _lock = d.lock()?;
        let fresh = self.preview(p.operation, pkg)?;
        if fresh.revision != p.revision {
            return Err("Vista previa obsoleta".into());
        }
        not_running(&d)?;
        if p.operation == Operation::Recover {
            report(Progress {
                stage: Stage::Recovering,
                bytes: 0,
                total: None,
            });
            return journal::recover(&d);
        }
        let needed = pkg
            .map_or(0, |p| {
                p.components()
                    .iter()
                    .map(|(_, b)| b.len() as u64)
                    .sum::<u64>()
            })
            .saturating_add(128 * 1024 * 1024);
        d.check_space(needed)?;
        let changes = if p.operation == Operation::Uninstall {
            Part::ALL.into_iter().map(|part| (part, None)).collect()
        } else {
            let pkg = pkg.ok_or("Falta paquete")?;
            let mut changes = Vec::new();
            let mut hashes = Vec::new();
            for part in &Part::ALL[..4] {
                let bytes = pkg
                    .components()
                    .iter()
                    .find(|(c, _)| *c == part.component())
                    .ok_or("Componente ausente")?
                    .1
                    .clone();
                hashes.push(journal::digest(&bytes));
                changes.push((*part, Some(bytes)));
            }
            let receipt = Receipt {
                format: 1,
                version: pkg.package().version.clone(),
                hashes,
            };
            changes.push((
                Part::Receipt,
                Some(serde_json::to_vec(&receipt).map_err(err)?),
            ));
            changes
        };
        report(Progress {
            stage: Stage::Installing,
            bytes: 0,
            total: None,
        });
        journal::execute(&d, &p.revision, &changes)
    }
    fn recover(&self, _: &Report) -> Result<()> {
        let d = Disk::open()?;
        let _lock = d.lock()?;
        not_running(&d)?;
        journal::recover(&d)
    }
}
