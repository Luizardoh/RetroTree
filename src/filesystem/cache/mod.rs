//! Persistent cache. All methods perform blocking I/O and belong on a worker.
mod codec;
mod identity;
pub use crate::filesystem::index::Changes;
pub use identity::Scope;

use crate::filesystem::index::{DirectorySummary, Index};
use crate::filesystem::scanner::{self, ScanLimits, ScanProgress, ScanStatus};
use crate::storage::{self, DirectoryReader, Entry, StorageAdapter};
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const MAX_DISK: u64 = 1024 * 1024 * 1024;
const MAX_RECORDS: usize = 10_000;

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "caché corrupta o incompatible; reconstruir con R",
    )
}
fn cancelled() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "operación cancelada")
}

fn prospective_directory(path: &Path) -> io::Result<PathBuf> {
    if !path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(io::Error::other(
            "la ruta de caché debe ser absoluta y sin ..",
        ));
    }
    let mut existing = path;
    while !existing.try_exists()? {
        existing = existing
            .parent()
            .ok_or_else(|| io::Error::other("ruta de caché inválida"))?;
    }
    let suffix = path.strip_prefix(existing).map_err(|_| invalid())?;
    Ok(existing.canonicalize()?.join(suffix))
}

fn normalized(mut e: Entry) -> Entry {
    if e.kind != storage::EntryKind::File || !e.links.is_some_and(|n| n > 1) {
        e.links = None;
    } else {
        e.links = Some(2);
    }
    e
}

fn put_delta(data: &mut Vec<u8>, index: &Index, path: &Path, entries: &[Entry]) -> io::Result<()> {
    let mut old: HashMap<_, _> = index
        .listing(path)?
        .into_iter()
        .map(|e| (e.name.clone(), e))
        .collect();
    let mut upserts = Vec::new();
    for entry in entries {
        let entry = normalized(entry.clone());
        if old.remove(&entry.name).as_ref() != Some(&entry) {
            upserts.push(entry);
        }
    }
    codec::put_u32(data, old.len() as u32);
    for name in old.into_keys() {
        codec::put_path(data, Path::new(&name))?;
    }
    codec::put_u32(data, upserts.len() as u32);
    for entry in &upserts {
        codec::put_entry(data, entry)?;
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Smart,
    Manual,
    Full,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Scan,
    Cache,
}

pub struct Session {
    pub scope: Scope,
    pub index: Arc<Index>,
    pub origin: Origin,
    pub last_full: Option<u64>,
    pub last_verified: Option<u64>,
    pub load_ms: u128,
    pub scan_ms: u128,
    pub save_ms: u128,
    pub update_ms: u128,
    pub disk_bytes: u64,
    pub written_bytes: u64,
    pub consulted: u64,
    pub changes: Changes,
    pub issues: Vec<(PathBuf, String)>,
    pub recovered_tail: bool,
    path: PathBuf,
    _lock: Option<File>,
    end: u64,
    records: usize,
    poisoned: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SmartRefreshStats {
    pub directories_checked: u64,
    pub entries_checked: u64,
    pub directories_changed: u64,
    pub written_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmartCheckReason {
    SurfaceCheck,
    ObservableChange,
    NewDirectory,
    IncompleteRecovery,
}

impl SmartCheckReason {
    pub fn label(self) -> &'static str {
        match self {
            Self::SurfaceCheck => "comprobación superficial",
            Self::ObservableChange => "cambio observable",
            Self::NewDirectory => "directorio nuevo",
            Self::IncompleteRecovery => "recuperación de rama incompleta",
        }
    }
}

impl Session {
    /// Reconcile the authorized root and only descend into directories whose
    /// observed identity or modification time changed. New directories are
    /// scanned recursively so their initial subtree is immediately usable.
    pub fn smart_refresh(
        &mut self,
        cancel: &AtomicBool,
        progress: &Mutex<ScanProgress>,
    ) -> io::Result<SmartRefreshStats> {
        self.smart_refresh_with_snapshot(cancel, progress, &mut |_, _, _| {})
    }

    pub fn smart_refresh_with_snapshot(
        &mut self,
        cancel: &AtomicBool,
        progress: &Mutex<ScanProgress>,
        publish: &mut dyn FnMut(Arc<Index>, PathBuf, SmartCheckReason),
    ) -> io::Result<SmartRefreshStats> {
        let mut stats = SmartRefreshStats::default();
        let mut pending = vec![(PathBuf::new(), false)];
        let mut visited = std::collections::HashSet::new();
        while let Some((path, recursive_new)) = pending.pop() {
            let check_started = Instant::now();
            let initial_reason = if recursive_new {
                SmartCheckReason::NewDirectory
            } else if self
                .index
                .find(&path)
                .is_some_and(|id| !self.index.nodes()[id as usize].complete)
            {
                SmartCheckReason::IncompleteRecovery
            } else {
                SmartCheckReason::SurfaceCheck
            };
            {
                let mut current = progress.lock().unwrap_or_else(|e| e.into_inner());
                current.current_directory = path.clone();
                current.current_reason = initial_reason.label().into();
                current.entries = stats.entries_checked;
                current.directories = stats.directories_checked;
            }
            if cancel.load(Ordering::Acquire) {
                return Err(cancelled());
            }
            if !visited.insert(path.clone()) {
                continue;
            }
            if recursive_new {
                let before = self.written_bytes;
                self.update(&path, true, cancel, progress)?;
                publish(
                    Arc::clone(&self.index),
                    path.clone(),
                    SmartCheckReason::NewDirectory,
                );
                stats.entries_checked = stats.entries_checked.saturating_add(self.consulted);
                let scanned = progress.lock().unwrap_or_else(|e| e.into_inner());
                stats.directories_checked = stats
                    .directories_checked
                    .saturating_add(scanned.directories);
                drop(scanned);
                stats.written_bytes = stats
                    .written_bytes
                    .saturating_add(self.written_bytes.saturating_sub(before));
                stats.directories_changed += 1;
                self.publish_smart_progress(
                    progress,
                    &stats,
                    &path,
                    SmartCheckReason::NewDirectory,
                );
                smart_trace(&path, SmartCheckReason::NewDirectory, check_started);
                continue;
            }
            let was_incomplete = self
                .index
                .find(&path)
                .is_some_and(|id| !self.index.nodes()[id as usize].complete);
            let adapter = storage::open_root(&self.scope.logical_root)?;
            let stamp = adapter
                .directory_stamp(&path)?
                .ok_or_else(|| io::Error::other("sin marca segura del directorio"))?;
            let mut reader = adapter.open_directory(&path)?;
            let mut current = Vec::new();
            while let Some(entry) = reader.next_entry()? {
                if cancel.load(Ordering::Acquire) {
                    return Err(cancelled());
                }
                current.push(normalized(entry));
            }
            if adapter.directory_stamp(&path)? != Some(stamp) {
                return Err(io::Error::other("el directorio cambió durante la lectura"));
            }
            stats.directories_checked = stats.directories_checked.saturating_add(1);
            stats.entries_checked = stats.entries_checked.saturating_add(current.len() as u64);
            let mut old = self.index.listing(&path)?;
            old.iter_mut()
                .for_each(|entry| *entry = normalized(entry.clone()));
            current.sort_by(|a, b| a.name.cmp(&b.name));
            old.sort_by(|a, b| a.name.cmp(&b.name));
            if current == old {
                if was_incomplete {
                    let before = self.written_bytes;
                    self.update(&path, false, cancel, progress)?;
                    publish(
                        Arc::clone(&self.index),
                        path.clone(),
                        SmartCheckReason::IncompleteRecovery,
                    );
                    stats.written_bytes = stats
                        .written_bytes
                        .saturating_add(self.written_bytes.saturating_sub(before));
                    stats.directories_changed = stats.directories_changed.saturating_add(1);
                    self.publish_smart_progress(
                        progress,
                        &stats,
                        &path,
                        SmartCheckReason::IncompleteRecovery,
                    );
                    smart_trace(&path, SmartCheckReason::IncompleteRecovery, check_started);
                    for entry in &current {
                        if entry.kind == storage::EntryKind::Directory {
                            let child = path.join(&entry.name);
                            if self
                                .index
                                .find(&child)
                                .is_some_and(|id| !self.index.nodes()[id as usize].complete)
                            {
                                pending.push((child, false));
                            }
                        }
                    }
                } else {
                    self.publish_smart_progress(
                        progress,
                        &stats,
                        &path,
                        SmartCheckReason::SurfaceCheck,
                    );
                    smart_trace(&path, SmartCheckReason::SurfaceCheck, check_started);
                }
                continue;
            }
            progress
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .current_reason = SmartCheckReason::ObservableChange.label().into();
            let old_by_name: HashMap<_, _> = old.iter().map(|entry| (&entry.name, entry)).collect();
            let mut changed_dirs = Vec::new();
            let mut new_dirs = Vec::new();
            for entry in &current {
                if entry.kind != storage::EntryKind::Directory {
                    continue;
                }
                match old_by_name.get(&entry.name) {
                    Some(previous)
                        if previous.kind == storage::EntryKind::Directory
                            && (previous.identity != entry.identity
                                || previous.modified_ns != entry.modified_ns) =>
                    {
                        changed_dirs.push(path.join(&entry.name));
                    }
                    None => new_dirs.push(path.join(&entry.name)),
                    Some(previous) if previous.kind != storage::EntryKind::Directory => {
                        new_dirs.push(path.join(&entry.name));
                    }
                    _ => {}
                }
            }
            let before = self.written_bytes;
            self.update(&path, false, cancel, progress)?;
            publish(
                Arc::clone(&self.index),
                path.clone(),
                SmartCheckReason::ObservableChange,
            );
            stats.written_bytes = stats
                .written_bytes
                .saturating_add(self.written_bytes.saturating_sub(before));
            stats.directories_changed = stats.directories_changed.saturating_add(1);
            self.publish_smart_progress(
                progress,
                &stats,
                &path,
                SmartCheckReason::ObservableChange,
            );
            smart_trace(&path, SmartCheckReason::ObservableChange, check_started);
            for entry in &current {
                if entry.kind == storage::EntryKind::Directory {
                    let child = path.join(&entry.name);
                    if self
                        .index
                        .find(&child)
                        .is_some_and(|id| !self.index.nodes()[id as usize].complete)
                    {
                        pending.push((child, false));
                    }
                }
            }
            for child in new_dirs {
                pending.push((child, true));
            }
            for child in changed_dirs {
                pending.push((child, false));
            }
        }
        Ok(stats)
    }

    fn publish_smart_progress(
        &self,
        progress: &Mutex<ScanProgress>,
        stats: &SmartRefreshStats,
        path: &Path,
        reason: SmartCheckReason,
    ) {
        let mut current = progress.lock().unwrap_or_else(|e| e.into_inner());
        current.current_directory = path.to_owned();
        current.current_reason = reason.label().into();
        current.entries = stats.entries_checked;
        current.directories = stats.directories_checked;
    }

    /// Replace the base and journal using the existing index. No filesystem scan.
    /// A failed or cancelled save leaves the previous cache in place.
    pub fn compact(&mut self, cancel: &AtomicBool) -> io::Result<()> {
        if self.poisoned || !self.is_persistent() {
            return Err(io::Error::other("sesión sin caché válida"));
        }
        let start = Instant::now();
        let data = header(
            &self.scope,
            &self.index,
            self.last_full,
            self.last_verified,
            &self.issues,
            cancel,
        )?;
        let bytes = save_base(&self.path, &data, cancel)?;
        self.end = bytes;
        self.disk_bytes = bytes;
        self.written_bytes = bytes;
        self.records = 0;
        self.recovered_tail = false;
        self.update_ms = start.elapsed().as_millis();
        self.consulted = 0;
        self.changes = Changes::default();
        Ok(())
    }
    pub fn is_persistent(&self) -> bool {
        self._lock.is_some()
    }
    pub fn directories(&self, path: &Path) -> Vec<DirectorySummary> {
        self.index.directories(path)
    }

    /// Mark a branch and its ancestors stale, persisting the state in the journal.
    pub fn mark_stale(&mut self, path: &Path) -> io::Result<()> {
        storage::validate_relative(path)?;
        if self.poisoned || self.records >= MAX_RECORDS {
            return Err(io::Error::other("session unavailable for stale marker"));
        }
        if self.index.find(path).is_none() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "branch no longer exists",
            ));
        }
        Arc::make_mut(&mut self.index).invalidate(path);
        if !self.is_persistent() {
            return Ok(());
        }
        let at = now();
        let mut data = vec![4];
        codec::put_u64(&mut data, (self.records + 1) as u64);
        codec::put_u64(&mut data, at);
        codec::put_path(&mut data, path)?;
        let mut file = OpenOptions::new().write(true).open(&self.path)?;
        file.set_len(self.end)?;
        file.seek(std::io::SeekFrom::Start(self.end))?;
        let bytes = codec::write_frame(&mut file, &data)?;
        file.sync_all()?;
        self.end += bytes;
        self.disk_bytes = self.end;
        self.written_bytes = bytes;
        self.records += 1;
        self.last_verified = Some(at);
        Ok(())
    }
}

fn smart_trace(path: &Path, reason: SmartCheckReason, started: Instant) {
    if std::env::var_os("RETROTREE_SMART_TRACE").is_some() {
        eprintln!(
            "RETROTREE_SMART_TRACE path={} reason={} duration_ms={}",
            path.display(),
            reason.label(),
            started.elapsed().as_millis()
        );
    }
}

fn header(
    scope: &Scope,
    index: &Index,
    full: Option<u64>,
    verified: Option<u64>,
    issues: &[(PathBuf, String)],
    cancel: &AtomicBool,
) -> io::Result<Vec<u8>> {
    let mut data = vec![0, if cfg!(windows) { 1 } else { 2 }];
    codec::put_scope(&mut data, scope)?;
    codec::put_u64(&mut data, full.unwrap_or(0));
    codec::put_u64(&mut data, verified.unwrap_or(0));
    codec::put_u32(&mut data, issues.len().min(32) as u32);
    for (path, message) in issues.iter().take(32) {
        codec::put_path(&mut data, path)?;
        codec::put_message(&mut data, message)?;
    }
    codec::put_tree(&mut data, index, 0, cancel)?;
    Ok(data)
}

fn save_base(path: &Path, data: &[u8], cancel: &AtomicBool) -> io::Result<u64> {
    let tmp = path.with_extension(format!("tmp-{}-{}", std::process::id(), now()));
    let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    let result = (|| {
        file.write_all(codec::MAGIC)?;
        file.write_all(&codec::VERSION.to_le_bytes())?;
        let bytes = codec::write_frame(&mut file, data)? + 12;
        if cancel.load(Ordering::Acquire) {
            return Err(cancelled());
        }
        file.sync_all()?;
        if cancel.load(Ordering::Acquire) {
            return Err(cancelled());
        }
        drop(file);
        fs::rename(&tmp, path)?;
        #[cfg(unix)]
        if let Some(parent) = path.parent() {
            File::open(parent)?.sync_all()?;
        }
        Ok(bytes)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Open a cache or build it on first use. Corruption requires an explicit rebuild.
pub fn open(
    root: &Path,
    cache_dir: &Path,
    rebuild: bool,
    cancel: &AtomicBool,
    progress: &Mutex<ScanProgress>,
) -> io::Result<Session> {
    let start = Instant::now();
    if cancel.load(Ordering::Acquire) {
        return Err(cancelled());
    }
    let scope = match identity::identify(root) {
        Ok(scope) => scope,
        Err(error) => return scan_without_cache(root, error, cancel, progress),
    };
    let prospective = prospective_directory(cache_dir)?;
    #[cfg(target_os = "linux")]
    if storage::protected_system_path(&prospective) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "caché en ruta del sistema",
        ));
    }
    if prospective.starts_with(&scope.real_root) {
        return Err(io::Error::other(
            "la caché debe estar fuera de la raíz escaneada",
        ));
    }
    fs::create_dir_all(cache_dir)?;
    let dir = cache_dir.canonicalize()?;
    #[cfg(target_os = "linux")]
    if storage::protected_system_path(&dir) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "caché en ruta del sistema",
        ));
    }
    if dir.starts_with(&scope.real_root) {
        return Err(io::Error::other(
            "la caché debe estar fuera de la raíz escaneada",
        ));
    }
    let mut key = Vec::new();
    codec::put_scope(&mut key, &scope)?;
    let path = dir.join(format!("rt-{:016x}.rtc", codec::checksum(&key)));
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.with_extension("lock"))?;
    lock.try_lock()
        .map_err(|e| io::Error::other(format!("caché en uso: {e}")))?;
    if rebuild || !path.try_exists()? {
        let adapter = storage::open_root(root)?;
        let scan_start = Instant::now();
        let result = scanner::scan(
            adapter.as_ref(),
            root.file_name().unwrap_or_default().to_owned(),
            ScanLimits::default(),
            cancel,
            progress,
        )?;
        let scan_ms = scan_start.elapsed().as_millis();
        if result.status == ScanStatus::Cancelled || cancel.load(Ordering::Acquire) {
            return Err(cancelled());
        }
        if result.status != ScanStatus::Complete && path.try_exists()? {
            return Err(io::Error::other(
                "escaneo parcial; se conserva la caché anterior",
            ));
        }
        if identity::identify(root)? != scope {
            return Err(io::Error::other("la raíz cambió durante el escaneo"));
        }
        let at = now();
        let mut index = result.index;
        if result.status == ScanStatus::Complete {
            index.mark_verified(at);
        }
        let issues: Vec<_> = result
            .issues
            .into_iter()
            .map(|i| (i.relative_path, i.message))
            .collect();
        let full = (result.status == ScanStatus::Complete).then_some(at);
        let save_start = Instant::now();
        let data = header(&scope, &index, full, full, &issues, cancel)?;
        let bytes = save_base(&path, &data, cancel)?;
        let save_ms = save_start.elapsed().as_millis();
        return Ok(Session {
            scope,
            index: Arc::new(index),
            origin: Origin::Scan,
            last_full: full,
            last_verified: full,
            load_ms: start.elapsed().as_millis(),
            scan_ms,
            save_ms,
            update_ms: 0,
            disk_bytes: bytes,
            written_bytes: bytes,
            consulted: result.progress.entries,
            changes: Changes::default(),
            issues,
            recovered_tail: false,
            path,
            _lock: Some(lock),
            end: bytes,
            records: 0,
            poisoned: false,
        });
    }
    let file = File::open(&path)?;
    let disk_bytes = file.metadata()?.len();
    if disk_bytes > MAX_DISK {
        return Err(invalid());
    }
    use std::io::Read;
    let mut file = io::BufReader::with_capacity(64 * 1024, file);
    let mut magic = [0; 8];
    let mut version = [0; 4];
    file.read_exact(&mut magic).map_err(|_| invalid())?;
    file.read_exact(&mut version).map_err(|_| invalid())?;
    let version = u32::from_le_bytes(version);
    if &magic != codec::MAGIC || !(1..=codec::VERSION).contains(&version) {
        return Err(invalid());
    }
    let ((mut index, full, base_verified, issues), base_bytes) =
        codec::read_frame(&mut file, disk_bytes.saturating_sub(12), cancel, |d| {
            if d.byte()? != 0 || d.byte()? != if cfg!(windows) { 1 } else { 2 } {
                return Err(invalid());
            }
            if codec::get_scope(d)? != scope {
                return Err(io::Error::other(
                    "identidad de caché incorrecta; reconstruir con R",
                ));
            }
            let full = match d.u64()? {
                0 => None,
                n => Some(n),
            };
            let base_verified = if version >= 2 {
                match d.u64()? {
                    0 => None,
                    n => Some(n),
                }
            } else {
                full
            };
            let count = d.u32()? as usize;
            if count > 32 {
                return Err(invalid());
            }
            let mut issues = Vec::new();
            for _ in 0..count {
                issues.push((codec::get_path(d)?, codec::get_message(d)?));
            }
            let index = codec::get_tree(d, cancel)?;
            Ok((index, full, base_verified, issues))
        })?
        .ok_or_else(invalid)?;
    let mut end = 12 + base_bytes;
    let mut records = 0;
    let mut verified = base_verified;
    let recovered = loop {
        if cancel.load(Ordering::Acquire) {
            return Err(cancelled());
        }
        let Some((at, frame_bytes)) =
            codec::read_frame(&mut file, disk_bytes.saturating_sub(end), cancel, |d| {
                if records >= MAX_RECORDS {
                    return Err(invalid());
                }
                let tag = d.byte()?;
                if d.u64()? != (records + 1) as u64 {
                    return Err(invalid());
                }
                let at = d.u64()?;
                let branch = codec::get_path(d)?;
                match tag {
                    1 => {
                        let n = d.u32()? as usize;
                        if n > codec::MAX_NODES {
                            return Err(invalid());
                        }
                        let mut entries = Vec::new();
                        for _ in 0..n {
                            entries.push(codec::get_entry(d)?);
                        }
                        index
                            .refresh_listing(&branch, &entries, at, codec::MAX_NODES)
                            .map_err(|_| invalid())?;
                    }
                    2 => {
                        let tree = codec::get_tree(d, cancel)?;
                        index
                            .replace_branch(&branch, &tree, at, codec::MAX_NODES)
                            .map_err(|_| invalid())?;
                    }
                    3 => {
                        let removed = d.u32()? as usize;
                        if removed > codec::MAX_NODES {
                            return Err(invalid());
                        }
                        let mut names = Vec::new();
                        for _ in 0..removed {
                            let name = codec::get_path(d)?;
                            if name.components().count() != 1 {
                                return Err(invalid());
                            }
                            names.push(name.into_os_string());
                        }
                        let added = d.u32()? as usize;
                        if added > codec::MAX_NODES {
                            return Err(invalid());
                        }
                        let mut updates = Vec::new();
                        for _ in 0..added {
                            updates.push(codec::get_entry(d)?);
                        }
                        if removed + added <= 32 {
                            index
                                .apply_small_delta(&branch, &names, &updates, at)
                                .map_err(|_| invalid())?;
                        } else {
                            let mut entries: HashMap<_, _> = index
                                .listing(&branch)
                                .map_err(|_| invalid())?
                                .into_iter()
                                .map(|e| (e.name.clone(), e))
                                .collect();
                            for name in names {
                                if entries.remove(&name).is_none() {
                                    return Err(invalid());
                                }
                            }
                            let mut seen = std::collections::HashSet::new();
                            for entry in updates {
                                if !seen.insert(entry.name.clone()) {
                                    return Err(invalid());
                                }
                                entries.insert(entry.name.clone(), entry);
                            }
                            index
                                .refresh_listing(
                                    &branch,
                                    &entries.into_values().collect::<Vec<_>>(),
                                    at,
                                    codec::MAX_NODES,
                                )
                                .map_err(|_| invalid())?;
                        }
                    }
                    4 => index.invalidate(&branch),
                    _ => return Err(invalid()),
                }
                Ok(at)
            })?
        else {
            break disk_bytes != end;
        };
        records += 1;
        verified = Some(at);
        end += frame_bytes;
    };
    Ok(Session {
        scope,
        index: Arc::new(index),
        origin: Origin::Cache,
        last_full: full,
        last_verified: verified,
        load_ms: start.elapsed().as_millis(),
        scan_ms: 0,
        save_ms: 0,
        update_ms: 0,
        disk_bytes,
        written_bytes: 0,
        consulted: 0,
        changes: Changes::default(),
        issues,
        recovered_tail: recovered,
        path,
        _lock: Some(lock),
        end,
        records,
        poisoned: false,
    })
}

fn scan_without_cache(
    root: &Path,
    error: io::Error,
    cancel: &AtomicBool,
    progress: &Mutex<ScanProgress>,
) -> io::Result<Session> {
    // Never load or write persistent data when the volume identity is uncertain.
    let adapter = storage::open_root(root)?;
    let real_root = root.canonicalize()?;
    let start = Instant::now();
    let result = scanner::scan(
        adapter.as_ref(),
        root.file_name().unwrap_or_default().to_owned(),
        ScanLimits::default(),
        cancel,
        progress,
    )?;
    if result.status == ScanStatus::Cancelled || cancel.load(Ordering::Acquire) {
        return Err(cancelled());
    }
    if root.canonicalize()? != real_root {
        return Err(io::Error::other("la raíz cambió durante el escaneo"));
    }
    let scan_ms = start.elapsed().as_millis();
    let full = (result.status == ScanStatus::Complete).then(now);
    let mut index = result.index;
    if let Some(at) = full {
        index.mark_verified(at);
    }
    let mut issues: Vec<_> = result
        .issues
        .into_iter()
        .map(|i| (i.relative_path, i.message))
        .collect();
    issues.insert(
        0,
        (
            PathBuf::new(),
            format!("identidad no verificable; sesión sin caché: {error}"),
        ),
    );
    Ok(Session {
        scope: Scope {
            volume: Vec::new(),
            root_id: 0,
            logical_root: root.to_owned(),
            real_root,
        },
        index: Arc::new(index),
        origin: Origin::Scan,
        last_full: full,
        last_verified: full,
        load_ms: scan_ms,
        scan_ms,
        save_ms: 0,
        update_ms: 0,
        disk_bytes: 0,
        written_bytes: 0,
        consulted: result.progress.entries,
        changes: Changes::default(),
        issues,
        recovered_tail: false,
        path: PathBuf::new(),
        _lock: None,
        end: 0,
        records: 0,
        poisoned: false,
    })
}

struct Subtree {
    adapter: Box<dyn StorageAdapter>,
    prefix: PathBuf,
}
impl StorageAdapter for Subtree {
    fn open_directory(&self, relative: &Path) -> io::Result<Box<dyn DirectoryReader>> {
        storage::validate_relative(relative)?;
        self.adapter.open_directory(&self.prefix.join(relative))
    }
    fn directory_stamp(&self, relative: &Path) -> io::Result<Option<u128>> {
        self.adapter.directory_stamp(&self.prefix.join(relative))
    }
    fn can_identify_hardlinks(&self) -> bool {
        self.adapter.can_identify_hardlinks()
    }
    fn supports_allocated_sizes(&self) -> bool {
        self.adapter.supports_allocated_sizes()
    }
}

impl Session {
    /// Verify one directory, or recursively replace a branch when explicitly requested.
    /// On persistence failure discard this session and reopen the last valid cache.
    pub fn update(
        &mut self,
        path: &Path,
        recursive: bool,
        cancel: &AtomicBool,
        progress: &Mutex<ScanProgress>,
    ) -> io::Result<()> {
        if self.poisoned {
            return Err(io::Error::other("sesión inválida; volver a cargar"));
        }
        let result = self.update_inner(path, recursive, cancel, progress);
        if result.is_err() {
            self.poisoned = true;
            Arc::make_mut(&mut self.index).invalidate(Path::new(""));
        }
        result
    }

    fn update_inner(
        &mut self,
        path: &Path,
        recursive: bool,
        cancel: &AtomicBool,
        progress: &Mutex<ScanProgress>,
    ) -> io::Result<()> {
        let start = Instant::now();
        storage::validate_relative(path)?;
        if self.records >= MAX_RECORDS {
            return Err(io::Error::other("límite de diario; reconstruir con F"));
        }
        if self.is_persistent() {
            let actual = identity::identify(&self.scope.logical_root)?;
            if actual != self.scope {
                return Err(io::Error::other("la identidad de la raíz cambió"));
            }
        } else if self.scope.logical_root.canonicalize()? != self.scope.real_root {
            return Err(io::Error::other("la raíz cambió durante la sesión"));
        }
        let adapter = storage::open_root(&self.scope.logical_root)?;
        let was_complete = self
            .index
            .find(path)
            .is_some_and(|id| self.index.nodes()[id as usize].complete);
        let stamp = adapter
            .directory_stamp(path)?
            .ok_or_else(|| io::Error::other("sin marca segura del directorio"))?;
        let at = now();
        let mut data = vec![if recursive { 2 } else { 3 }];
        codec::put_u64(&mut data, (self.records + 1) as u64);
        codec::put_u64(&mut data, at);
        codec::put_path(&mut data, path)?;
        let (entries, tree, consulted) = if recursive {
            let sub = Subtree {
                adapter,
                prefix: path.to_owned(),
            };
            let result = scanner::scan(
                &sub,
                path.file_name().unwrap_or_default().to_owned(),
                ScanLimits::default(),
                cancel,
                progress,
            )?;
            if result.status != ScanStatus::Complete {
                return Err(io::Error::other(
                    "rama incompleta o cancelada; se conserva la caché",
                ));
            }
            if sub.directory_stamp(Path::new(""))? != Some(stamp) {
                return Err(io::Error::other("la rama cambió durante la lectura"));
            }
            codec::put_tree(&mut data, &result.index, 0, cancel)?;
            (Vec::new(), Some(result.index), result.progress.entries)
        } else {
            let mut reader = adapter.open_directory(path)?;
            let mut entries: Vec<Entry> = Vec::new();
            let mut listing_progress = ScanProgress {
                current_directory: path.to_owned(),
                ..Default::default()
            };
            while let Some(entry) = reader.next_entry()? {
                if cancel.load(Ordering::Acquire) {
                    return Err(cancelled());
                }
                if entries.len() >= codec::MAX_NODES {
                    return Err(io::Error::other("límite de entradas"));
                }
                listing_progress.entries += 1;
                if entry.kind == storage::EntryKind::File {
                    listing_progress.files += 1;
                }
                if entry.kind == storage::EntryKind::Directory {
                    listing_progress.directories += 1;
                }
                entries.push(entry);
                if entries.len().is_multiple_of(256) {
                    *progress.lock().unwrap_or_else(|e| e.into_inner()) = listing_progress.clone();
                }
            }
            *progress.lock().unwrap_or_else(|e| e.into_inner()) = listing_progress;
            if adapter.directory_stamp(path)? != Some(stamp) {
                return Err(io::Error::other("el directorio cambió durante la lectura"));
            }
            put_delta(&mut data, &self.index, path, &entries)?;
            let n = entries.len() as u64;
            (entries, None, n)
        };
        if cancel.load(Ordering::Acquire) {
            return Err(cancelled());
        }
        if data.len() > codec::MAX_FRAME || self.end + data.len() as u64 + 20 > MAX_DISK {
            return Err(io::Error::other("límite de caché; reconstruir con F"));
        }
        // Validate on the live index before appending. Any write failure invalidates
        // the session, which the caller must discard.
        let changes = if let Some(tree) = tree {
            Arc::make_mut(&mut self.index).replace_branch(path, &tree, at, codec::MAX_NODES)?
        } else {
            Arc::make_mut(&mut self.index).refresh_listing(path, &entries, at, codec::MAX_NODES)?
        };
        self.changes = changes;
        self.consulted = consulted;
        self.last_verified = Some(at);
        self.written_bytes = 0;
        if self._lock.is_some()
            && (changes.added != 0
                || changes.removed != 0
                || changes.modified != 0
                || !was_complete)
        {
            let mut file = OpenOptions::new().write(true).open(&self.path)?;
            file.set_len(self.end)?;
            use std::io::SeekFrom;
            file.seek(SeekFrom::Start(self.end))?;
            let bytes = codec::write_frame(&mut file, &data)?;
            file.sync_all()?;
            self.end += bytes;
            self.disk_bytes = self.end;
            self.written_bytes = bytes;
            self.records += 1;
            self.recovered_tail = false;
        }
        self.update_ms = start.elapsed().as_millis();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_base_save_keeps_previous_file() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "retrotree-cache-save-test-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("cache.rtc");
        fs::write(&path, b"previous valid cache").unwrap();
        let result = save_base(&path, b"new cache", &AtomicBool::new(true));
        assert!(result.is_err());
        assert_eq!(fs::read(&path).unwrap(), b"previous valid cache");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn stale_branch_marker_survives_cache_reload() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "retrotree-stale-test-{}-{nonce}",
            std::process::id()
        ));
        let root = dir.join("root");
        fs::create_dir_all(root.join("branch")).unwrap();
        fs::write(root.join("branch/file.rom"), b"data").unwrap();
        let cache_path = dir.join("cache");
        let cancel = AtomicBool::new(false);
        let progress = Mutex::new(ScanProgress::default());
        let mut session = open(&root, &cache_path, false, &cancel, &progress).unwrap();
        let branch = Path::new("branch");
        assert!(session.index.nodes()[session.index.find(branch).unwrap() as usize].complete);
        session.mark_stale(branch).unwrap();
        drop(session);
        let reopened = open(&root, &cache_path, false, &cancel, &progress).unwrap();
        assert!(!reopened.index.nodes()[reopened.index.find(branch).unwrap() as usize].complete);
        drop(reopened);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn smart_refresh_skips_unchanged_branches_and_reconciles_changed_directory() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "retrotree-smart-refresh-{}-{nonce}",
            std::process::id()
        ));
        let root = dir.join("root");
        let cache_path = dir.join("cache");
        fs::create_dir_all(root.join("empty")).unwrap();
        fs::create_dir_all(root.join("unchanged")).unwrap();
        fs::write(root.join("unchanged/old.rom"), b"old").unwrap();
        let cancel = AtomicBool::new(false);
        let progress = Mutex::new(ScanProgress::default());
        let mut session = open(&root, &cache_path, false, &cancel, &progress).unwrap();
        let cached_view = Arc::clone(&session.index);
        std::thread::sleep(std::time::Duration::from_millis(5));
        fs::write(root.join("empty/new.rom"), b"new bytes").unwrap();
        let mut snapshots = Vec::new();
        let stats = session
            .smart_refresh_with_snapshot(&cancel, &progress, &mut |index, path, _reason| {
                snapshots.push((index, path));
            })
            .unwrap();
        assert_eq!(stats.directories_checked, 2);
        assert_eq!(stats.entries_checked, 3);
        assert!(stats.written_bytes > 0);
        assert_eq!(session.index.nodes()[0].logical, 12);
        assert!(session.index.find(Path::new("empty/new.rom")).is_some());
        assert!(cached_view.find(Path::new("empty/new.rom")).is_none());
        assert!(!snapshots.is_empty());
        assert!(
            snapshots
                .iter()
                .any(|(index, _)| { index.find(Path::new("empty/new.rom")).is_some() })
        );
        drop(session);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn smart_refresh_without_detectable_changes_does_not_write_cache() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "retrotree-smart-unchanged-{}-{nonce}",
            std::process::id()
        ));
        let root = dir.join("root");
        let cache_path = dir.join("cache");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("stable.rom"), b"stable").unwrap();
        let cancel = AtomicBool::new(false);
        let progress = Mutex::new(ScanProgress::default());
        let mut session = open(&root, &cache_path, false, &cancel, &progress).unwrap();
        let old_size = fs::metadata(&session.path).unwrap().len();
        let stats = session.smart_refresh(&cancel, &progress).unwrap();
        let new_size = fs::metadata(&session.path).unwrap().len();
        assert_eq!(stats.directories_checked, 1);
        assert_eq!(stats.entries_checked, 1);
        assert_eq!(stats.written_bytes, 0);
        assert_eq!(old_size, new_size);
        drop(session);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn smart_cancellation_keeps_already_reconciled_cache_results() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "retrotree-smart-cancel-{}-{nonce}",
            std::process::id()
        ));
        let root = dir.join("root");
        let cache_path = dir.join("cache");
        fs::create_dir_all(&root).unwrap();
        let cancel = AtomicBool::new(false);
        let progress = Mutex::new(ScanProgress::default());
        let mut session = open(&root, &cache_path, false, &cancel, &progress).unwrap();
        fs::create_dir_all(root.join("new/nested")).unwrap();
        fs::write(root.join("new/nested/game.rom"), b"fixture").unwrap();
        fs::create_dir_all(root.join("another/nested")).unwrap();
        fs::write(root.join("another/nested/other.rom"), b"fixture").unwrap();
        let result =
            session.smart_refresh_with_snapshot(&cancel, &progress, &mut |_, _, reason| {
                if reason == SmartCheckReason::NewDirectory {
                    cancel.store(true, Ordering::Release);
                }
            });
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Interrupted);
        drop(session);
        let reopened = open(
            &root,
            &cache_path,
            false,
            &AtomicBool::new(false),
            &progress,
        )
        .unwrap();
        assert!(
            reopened
                .index
                .find(Path::new("new/nested/game.rom"))
                .is_some()
        );
        drop(reopened);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn smart_refresh_recursively_indexes_new_directories() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "retrotree-smart-new-tree-{}-{nonce}",
            std::process::id()
        ));
        let root = dir.join("root");
        let cache_path = dir.join("cache");
        fs::create_dir_all(&root).unwrap();
        let cancel = AtomicBool::new(false);
        let progress = Mutex::new(ScanProgress::default());
        let mut session = open(&root, &cache_path, false, &cancel, &progress).unwrap();
        fs::create_dir_all(root.join("added/nested")).unwrap();
        fs::write(root.join("added/nested/new.rom"), b"new tree").unwrap();
        let stats = session.smart_refresh(&cancel, &progress).unwrap();
        assert!(
            session
                .index
                .find(Path::new("added/nested/new.rom"))
                .is_some()
        );
        assert_eq!(session.index.nodes()[0].logical, 8);
        assert!(stats.directories_checked >= 3);
        assert!(stats.entries_checked >= 3);
        drop(session);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn smart_refresh_reconciles_known_incomplete_branches_with_unchanged_parent_stamps() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "retrotree-smart-stale-branch-{}-{nonce}",
            std::process::id()
        ));
        let root = dir.join("root");
        let cache_path = dir.join("cache");
        fs::create_dir_all(root.join("x1/RetroTree_TEST/folder_A")).unwrap();
        fs::create_dir_all(root.join("x1/RetroTree_TEST/folder_B/subfolder")).unwrap();
        fs::create_dir_all(root.join("untouched/deep")).unwrap();
        let cancel = AtomicBool::new(false);
        let progress = Mutex::new(ScanProgress::default());
        let mut session = open(&root, &cache_path, false, &cancel, &progress).unwrap();
        session
            .mark_stale(Path::new("x1/RetroTree_TEST/folder_A"))
            .unwrap();
        session
            .mark_stale(Path::new("x1/RetroTree_TEST/folder_B/subfolder"))
            .unwrap();
        let test_dir = root.join("x1/RetroTree_TEST");
        for (path, size) in [
            (test_dir.join("archivo_1.bin"), 2 * 1024 * 1024),
            (test_dir.join("archivo_2.bin"), 4 * 1024 * 1024),
            (test_dir.join("folder_A/archivo_3.bin"), 8 * 1024 * 1024),
            (
                test_dir.join("folder_B/subfolder/archivo_4.bin"),
                16 * 1024 * 1024,
            ),
        ] {
            fs::File::create(path).unwrap().set_len(size).unwrap();
        }
        // Model a filesystem whose directory timestamp precision cannot expose
        // these deep edits to its ancestors. The incomplete cache branches must
        // still be reconciled when their immediate listings are unchanged.
        let adapter = storage::open_root(&root).unwrap();
        for id in 1..session.index.nodes.len() {
            let path = session.index.relative_path(id as u32);
            if session.index.nodes[id].kind == storage::EntryKind::Directory {
                let parent = path.parent().unwrap_or_else(|| Path::new(""));
                let name = path.file_name().unwrap();
                let mut reader = adapter.open_directory(parent).unwrap();
                while let Some(entry) = reader.next_entry().unwrap() {
                    if entry.name == name {
                        Arc::make_mut(&mut session.index).nodes[id].modified_ns = entry.modified_ns;
                        break;
                    }
                }
            }
        }

        let stats = session.smart_refresh(&cancel, &progress).unwrap();
        let base = Path::new("x1/RetroTree_TEST");
        assert_eq!(session.index.nodes()[0].logical, 30 * 1024 * 1024);
        assert_eq!(
            session.index.nodes()[session.index.find(base).unwrap() as usize].logical,
            30 * 1024 * 1024
        );
        for path in [
            "x1/RetroTree_TEST",
            "x1/RetroTree_TEST/folder_A",
            "x1/RetroTree_TEST/folder_B",
            "x1/RetroTree_TEST/folder_B/subfolder",
        ] {
            let id = session.index.find(Path::new(path)).unwrap();
            assert!(session.index.nodes()[id as usize].complete, "{path}");
        }
        assert_eq!(stats.directories_checked, 6);
        assert!(session.index.find(Path::new("untouched/deep")).is_some());
        assert!(
            session.index.nodes()
                [session.index.find(Path::new("untouched/deep")).unwrap() as usize]
                .complete
        );
        drop(session);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn unverifiable_identity_uses_memory_only() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "retrotree-volatile-test-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("a"), [0; 3]).unwrap();
        let mut session = scan_without_cache(
            &dir,
            io::Error::other("fixture"),
            &AtomicBool::new(false),
            &Mutex::default(),
        )
        .unwrap();
        assert!(!session.is_persistent());
        assert_eq!(session.index.nodes()[0].logical, 3);
        fs::write(dir.join("b"), [0; 4]).unwrap();
        session
            .update(
                Path::new(""),
                false,
                &AtomicBool::new(false),
                &Mutex::default(),
            )
            .unwrap();
        assert_eq!(session.index.nodes()[0].logical, 7);
        assert_eq!(session.written_bytes, 0);
        drop(session);
        fs::remove_file(dir.join("a")).unwrap();
        fs::remove_file(dir.join("b")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
