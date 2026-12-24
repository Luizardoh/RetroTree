use super::{Rocknix, firmware};
use crate::{
    contracts::{InstallationState, *},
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
        let release = std::fs::read_to_string("/etc/os-release").map_err(err)?;
        if !firmware::is_rocknix_family(&release) {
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
        .map_err(|_| "Conflicto en .retrotree-manager/installed.json: recibo inválido. No se modificó ningún archivo.".to_owned())?;
    if let Some(r) = parsed {
        if r.format != 1 || r.hashes.len() != 4 || semver::Version::parse(&r.version).is_err() {
            return Err("Conflicto en .retrotree-manager/installed.json: recibo incompatible. No se modificó ningún archivo.".into());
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
    let manual = firmware::matches_manual_install(
        binary.as_deref(),
        launcher.as_deref(),
        auto.as_deref(),
        tools.as_deref(),
        include_bytes!("../../../packaging/rocknix/RetroTree.sh"),
        include_bytes!("../../../packaging/rocknix/090-retrotree"),
        include_bytes!("fixtures/090-retrotree-manual-v1"),
    );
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
                state: InstallationState::RecoveryPending,
            });
        }
        let (version, states) = snapshot(&d)?;
        let present = states.iter().any(|s| *s != FileState::Missing);
        let managed = states[4] == FileState::Owned;
        let state = firmware::installation_state(states);
        Ok(Installation {
            present,
            version,
            managed,
            recovery_pending: journal::pending(&d)?,
            state,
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
                description: vec![
                    "Estado actual: recuperación transaccional pendiente".into(),
                    "Versión actual: desconocida hasta completar la recuperación".into(),
                    "Versión del paquete: no aplica".into(),
                    "Archivos afectados: los destinos registrados en el diario durable".into(),
                    "Conflictos: la recuperación validará hashes y se detendrá ante cambios externos".into(),
                    "Respaldos: se restaurarán desde los respaldos del diario".into(),
                    "Caché y preferencias: se conservan".into(),
                    "Consecuencia: restaurar el estado previo de la última transacción".into(),
                ],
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
        let candidate = pkg.map(|p| p.package().version.as_str());
        let changes = planning::plan(op, states, version.as_deref(), candidate)?;
        let state = firmware::installation_state(states);
        let state_label = match state {
            InstallationState::NotInstalled => "Sin instalar",
            InstallationState::ManualUnknownVersion => "Instalación manual, versión desconocida",
            InstallationState::ManualKnownVersion => "Instalación manual",
            InstallationState::Managed => "Instalación administrada",
            InstallationState::Incomplete => "Instalación incompleta o dañada",
            InstallationState::Indeterminate => "Estado indeterminado",
            InstallationState::RecoveryPending => "Recuperación pendiente",
        };
        let mut description = vec![
            format!("Estado existente: {state_label}"),
            format!(
                "Versión actual: {}",
                version.as_deref().unwrap_or("desconocida")
            ),
            format!("Versión del paquete: {}", candidate.unwrap_or("no aplica")),
        ];
        let written: Vec<_> = changes
            .iter()
            .filter_map(|change| match change {
                Change::Write(component) => Some(planning::relative_path(*component)),
                Change::Remove(_) => None,
            })
            .collect();
        let removed: Vec<_> = changes
            .iter()
            .filter_map(|change| match change {
                Change::Remove(component) => Some(planning::relative_path(*component)),
                Change::Write(_) => None,
            })
            .collect();
        description.push("Archivos que serán sustituidos:".into());
        description.extend(written.iter().map(|path| format!("  {path}")));
        if written.is_empty() {
            description.push("  ninguno".into());
        }
        description.push("Archivos que serán retirados:".into());
        description.extend(removed.iter().map(|path| format!("  {path}")));
        if removed.is_empty() {
            description.push("  ninguno".into());
        }
        description.push(
            "Conflictos: ninguno; los destinos coinciden con archivos ausentes o reconocidos"
                .into(),
        );
        let backups: Vec<_> = changes
            .iter()
            .filter_map(|change| {
                let component = match change {
                    Change::Write(component) | Change::Remove(component) => *component,
                };
                (planning::COMPONENTS
                    .iter()
                    .position(|candidate| *candidate == component)
                    .is_some_and(|index| states[index] != FileState::Missing))
                .then_some(planning::relative_path(component))
            })
            .collect();
        description.push("Archivos que serán respaldados:".into());
        description.extend(backups.iter().map(|path| format!("  {path}")));
        if backups.is_empty() {
            description.push("  ninguno".into());
        }
        description.push("Caché y preferencias: se conservan intactas".into());
        description.push(match op {
            Operation::MigrateManual => "Consecuencia: migrar los archivos manuales reconocidos, guardar sus respaldos y registrar la versión del paquete".into(),
            Operation::Install => "Consecuencia: instalar los componentes verificados en las rutas fijas y escribir el recibo del Manager".into(),
            Operation::Uninstall => "Consecuencia: retirar solo componentes identificados como administrados".into(),
            _ => "Consecuencia: sustituir solo los componentes reconocidos y registrar la transacción para recuperación".into(),
        });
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
