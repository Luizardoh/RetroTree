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
    os::unix::{fs::MetadataExt, io::AsRawFd},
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
const MAX_CACHE_FILES: usize = 512;
const MAX_CACHE_BYTES: u64 = 512 * 1024 * 1024;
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
            Slot::Part(Part::AnalyzerCacheFile(name)) if recognized_cache_file(&name) => {
                ("retrotree/cache", name)
            }
            Slot::Part(Part::AnalyzerCacheFile(_)) | Slot::Part(Part::AnalyzerCacheDirectory) => {
                return Err(io::Error::other("Ruta de caché no permitida"));
            }
            Slot::Journal => (".retrotree-manager", "journal.json".into()),
            Slot::Backup(i) if i < 1024 => (".retrotree-manager", format!("backup-{i}")),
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
    fn cache_dir(&self, create: bool) -> Result<Option<OwnedFd>> {
        let Some(retro) = self.dir("retrotree", false).map_err(err)? else {
            return Ok(None);
        };
        match rfs::openat2(&retro, "cache", DIR, Mode::empty(), RESOLVE) {
            Ok(fd) => Ok(Some(fd)),
            Err(rustix::io::Errno::NOENT) if !create => Ok(None),
            Err(rustix::io::Errno::NOENT) => {
                match rfs::mkdirat(&retro, "cache", Mode::from_raw_mode(0o700)) {
                    Ok(()) | Err(rustix::io::Errno::EXIST) => {}
                    Err(e) => return Err(err(e)),
                }
                rfs::fsync(&retro).map_err(err)?;
                rfs::openat2(&retro, "cache", DIR, Mode::empty(), RESOLVE)
                    .map(Some)
                    .map_err(err)
            }
            Err(e) => Err(err(e)),
        }
    }
}
fn recognized_cache_file(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("rt-") else {
        return false;
    };
    let Some((key, suffix)) = rest.split_once('.') else {
        return false;
    };
    key.len() == 16
        && key.bytes().all(|b| b.is_ascii_hexdigit())
        && matches!(suffix, "rtc" | "lock")
}

fn cache_files(d: &Disk) -> Result<Vec<(String, Vec<u8>)>> {
    let Some(dir) = d.cache_dir(false)? else {
        return Ok(Vec::new());
    };
    let path = format!("/proc/self/fd/{}", dir.as_raw_fd());
    let entries = std::fs::read_dir(path).map_err(err)?;
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry.map_err(err)?;
        let raw = entry.file_name();
        let Some(name) = raw.to_str() else {
            return Err(
                "Conflicto en retrotree/cache: nombre no UTF-8; no se eliminó ningún archivo"
                    .into(),
            );
        };
        if !recognized_cache_file(name) {
            return Err(format!(
                "Conflicto en retrotree/cache/{name}: archivo desconocido; no se eliminó ningún archivo"
            ));
        }
        names.push(name.to_owned());
        if names.len() > MAX_CACHE_FILES {
            return Err("Demasiados archivos de caché para una transacción segura; no se eliminó ningún archivo".into());
        }
    }
    names.sort();
    let mut total = 0u64;
    let mut files = Vec::with_capacity(names.len());
    for name in names {
        let bytes = d
            .read(Slot::Part(Part::AnalyzerCacheFile(name.clone())))?
            .ok_or("La caché cambió durante la vista previa")?;
        total = total.saturating_add(bytes.len() as u64);
        if total > MAX_CACHE_BYTES {
            return Err("Caché demasiado grande para respaldarla con seguridad; no se eliminó ningún archivo".into());
        }
        files.push((name, bytes));
    }
    Ok(files)
}
fn cache_expected_parts(
    files: &[(String, Vec<u8>)],
    directory: bool,
) -> Vec<(Part, Option<String>)> {
    let mut expected: Vec<_> = files
        .iter()
        .map(|(name, bytes)| {
            (
                Part::AnalyzerCacheFile(name.clone()),
                Some(journal::digest(bytes)),
            )
        })
        .collect();
    if directory {
        expected.push((Part::AnalyzerCacheDirectory, Some(journal::digest(&[]))));
    }
    expected
}
fn data_uninstall_revision(base: &str, expected: &[(Part, Option<String>)]) -> Result<String> {
    Ok(journal::digest(
        &serde_json::to_vec(&(base, expected)).map_err(err)?,
    ))
}
impl Store for Disk {
    fn read(&self, slot: Slot) -> Result<Option<Vec<u8>>> {
        if matches!(&slot, Slot::Part(Part::AnalyzerCacheDirectory)) {
            return Ok(self.cache_dir(false)?.map(|_| Vec::new()));
        }
        let (dir, name) = Self::location(slot.clone()).map_err(err)?;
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
        if matches!(&slot, Slot::Part(Part::AnalyzerCacheDirectory)) {
            if !data.is_empty() {
                return Err("Marcador de directorio de caché inválido".into());
            }
            self.cache_dir(true)?;
            return Ok(());
        }
        if data.len() as u64 > MAX {
            return Err("Archivo demasiado grande".into());
        }
        let (dir, name) = Self::location(slot.clone()).map_err(err)?;
        let fd = if dir == "retrotree/cache" {
            self.cache_dir(true)?.ok_or("Directorio ausente")?
        } else {
            self.dir(dir, true)
                .map_err(err)?
                .ok_or("Directorio ausente")?
        };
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
        if matches!(&slot, Slot::Part(Part::AnalyzerCacheDirectory)) {
            let Some(retro) = self.dir("retrotree", false).map_err(err)? else {
                return Ok(());
            };
            return match rfs::unlinkat(&retro, "cache", AtFlags::REMOVEDIR) {
                Ok(()) => rfs::fsync(&retro).map_err(err),
                Err(rustix::io::Errno::NOENT) => Ok(()),
                Err(e) => Err(err(e)),
            };
        }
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
            states[i] = match d.read(Slot::Part(p.clone()))? {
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
        let cache = if op == Operation::UninstallAllData {
            cache_files(&d)?
        } else {
            Vec::new()
        };
        let cache_directory = op == Operation::UninstallAllData && d.cache_dir(false)?.is_some();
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
        description.extend(
            cache
                .iter()
                .map(|(name, _)| format!("  retrotree/cache/{name}")),
        );
        if cache_directory {
            description.push("  directorio retrotree/cache (si queda vacío)".into());
        }
        if matches!(op, Operation::Uninstall | Operation::UninstallAllData) {
            description
                .push("Directorio retrotree: se conserva; no se borra recursivamente".into());
        }
        if removed.is_empty() {
            if cache.is_empty() && !cache_directory {
                description.push("  ninguno".into());
            }
        }
        description.push(
            "Conflictos: ninguno; los destinos coinciden con archivos ausentes o reconocidos"
                .into(),
        );
        let mut backups: Vec<String> = changes
            .iter()
            .filter_map(|change| {
                let component = match change {
                    Change::Write(component) | Change::Remove(component) => *component,
                };
                (planning::COMPONENTS
                    .iter()
                    .position(|candidate| *candidate == component)
                    .is_some_and(|index| states[index] != FileState::Missing))
                .then_some(planning::relative_path(component).to_owned())
            })
            .collect();
        backups.extend(
            cache
                .iter()
                .map(|(name, _)| format!("retrotree/cache/{name}")),
        );
        if cache_directory {
            backups.push("retrotree/cache (directorio transaccional)".into());
        }
        description.push("Archivos que serán respaldados:".into());
        description.extend(backups.iter().map(|path| format!("  {path}")));
        if backups.is_empty() {
            description.push("  ninguno".into());
        }
        if op == Operation::UninstallAllData {
            description.push(format!(
                "Datos que se eliminarán: {} archivos de caché, {} bytes lógicos",
                cache.len(),
                cache
                    .iter()
                    .map(|(_, bytes)| bytes.len() as u64)
                    .sum::<u64>()
            ));
            description.push("Se conservan: preferencias del Manager (preferences.json) y paquetes locales (packages/)".into());
            description.push(
                "Preferencias propias del analizador: no hay un archivo separado en esta versión"
                    .into(),
            );
            description.push("Consecuencia: la próxima instalación reconstruirá el índice".into());
        } else if matches!(op, Operation::Uninstall) {
            description.push("Caché y preferencias del analizador: se conservan intactas".into());
            description.push("Se conservan: preferencias del Manager (preferences.json), paquetes locales (packages/) y retrotree/cache".into());
            description.push("Directorio retrotree/cache: se conserva".into());
        } else {
            description.push("Caché y preferencias: se conservan intactas".into());
        }
        let removable_bytes = if matches!(op, Operation::Uninstall | Operation::UninstallAllData) {
            let mut total = cache
                .iter()
                .map(|(_, bytes)| bytes.len() as u64)
                .sum::<u64>();
            for component in [
                Part::Executable,
                Part::Launcher,
                Part::Autostart,
                Part::ToolsLauncher,
                Part::Receipt,
            ] {
                total = total.saturating_add(
                    d.read(Slot::Part(component))?
                        .map_or(0, |bytes| bytes.len() as u64),
                );
            }
            Some(total)
        } else {
            None
        };
        if let Some(bytes) = removable_bytes {
            description.push(format!("Espacio lógico que se liberaría: {bytes} bytes (estimación segura por tamaño de archivo)"));
        }
        description.push(match op {
            Operation::MigrateManual => "Consecuencia: migrar los archivos manuales reconocidos, guardar sus respaldos y registrar la versión del paquete".into(),
            Operation::Install => "Consecuencia: instalar los componentes verificados en las rutas fijas y escribir el recibo del Manager".into(),
            Operation::Uninstall => "Consecuencia: retirar componentes administrados y conservar caché y preferencias del analizador".into(),
            Operation::UninstallAllData => "Consecuencia: retirar componentes administrados y los archivos de caché reconocidos".into(),
            _ => "Consecuencia: sustituir solo los componentes reconocidos y registrar la transacción para recuperación".into(),
        });
        let revision = if op == Operation::UninstallAllData {
            let expected = cache_expected_parts(&cache, cache_directory);
            data_uninstall_revision(&journal::revision(&d)?, &expected)?
        } else {
            journal::revision(&d)?
        };
        Ok(Preview {
            operation: op,
            description,
            revision,
        })
    }
    fn execute(&self, p: &Preview, pkg: Option<&VerifiedPackage>, report: &Report) -> Result<()> {
        let d = Disk::open()?;
        let _lock = d.lock()?;
        let base_revision = journal::revision(&d)?;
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
        let uninstall = matches!(
            p.operation,
            Operation::Uninstall | Operation::UninstallAllData
        );
        let cache = if p.operation == Operation::UninstallAllData {
            cache_files(&d)?
        } else {
            Vec::new()
        };
        let cache_directory =
            p.operation == Operation::UninstallAllData && d.cache_dir(false)?.is_some();
        let expected_parts = cache_expected_parts(&cache, cache_directory);
        if p.operation == Operation::UninstallAllData
            && data_uninstall_revision(&base_revision, &expected_parts)? != p.revision
        {
            return Err("La caché cambió. Revise la vista previa".into());
        }
        let changes = if uninstall {
            let mut changes: Vec<_> = Part::ALL.into_iter().map(|part| (part, None)).collect();
            if p.operation == Operation::UninstallAllData {
                changes.extend(
                    cache
                        .iter()
                        .map(|(name, _)| (Part::AnalyzerCacheFile(name.clone()), None)),
                );
                if cache_directory {
                    changes.push((Part::AnalyzerCacheDirectory, None));
                }
            }
            changes
        } else {
            let pkg = pkg.ok_or("Falta paquete")?;
            let mut changes = Vec::new();
            let mut hashes = Vec::new();
            for part in &Part::ALL[..4] {
                let component = part
                    .component()
                    .ok_or("Componente de instalación inválido")?;
                let bytes = pkg
                    .components()
                    .iter()
                    .find(|(c, _)| *c == component)
                    .ok_or("Componente ausente")?
                    .1
                    .clone();
                hashes.push(journal::digest(&bytes));
                changes.push((part.clone(), Some(bytes)));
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
        let needed = if uninstall {
            changes
                .iter()
                .map(|(part, _)| {
                    d.read(Slot::Part(part.clone()))
                        .map(|data| data.map_or(0, |bytes| bytes.len() as u64))
                })
                .collect::<Result<Vec<_>>>()?
                .into_iter()
                .sum::<u64>()
                .saturating_add(1024 * 1024)
        } else {
            pkg.map_or(0, |p| {
                p.components()
                    .iter()
                    .map(|(_, b)| b.len() as u64)
                    .sum::<u64>()
            })
            .saturating_add(128 * 1024 * 1024)
        };
        d.check_space(needed)?;
        report(Progress {
            stage: Stage::Installing,
            bytes: 0,
            total: None,
        });
        journal::execute_scoped(&d, &base_revision, &changes, &expected_parts)
    }
    fn recover(&self, _: &Report) -> Result<()> {
        let d = Disk::open()?;
        let _lock = d.lock()?;
        not_running(&d)?;
        journal::recover(&d)
    }
}

#[cfg(test)]
mod cache_path_tests {
    use super::recognized_cache_file;

    #[test]
    fn only_exact_analyzer_cache_names_are_eligible_for_removal() {
        for name in ["rt-0123456789abcdef.rtc", "rt-0123456789abcdef.lock"] {
            assert!(recognized_cache_file(name));
        }
        for name in [
            "preferences.json",
            "other.rtc",
            "rt-0123456789abcdeg.rtc",
            "rt-0123456789abcdef.backup",
            "rt-0123456789abcdef.rtc/child",
        ] {
            assert!(!recognized_cache_file(name));
        }
    }
}
