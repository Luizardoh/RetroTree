//! Persistent cache. All methods perform blocking I/O and belong on a worker.
mod codec;
mod identity;
mod ports;
pub use crate::filesystem::index::Changes;
pub use identity::Scope;

use crate::filesystem::index::{
    DirectorySummary, IDENTITY_EPOCH_CURRENT, IDENTITY_EPOCH_HISTORICAL, IDENTITY_EPOCH_REBOUND,
    Index,
};
use crate::filesystem::scanner::{self, ScanLimits, ScanProgress, ScanStatus};
use crate::storage::{self, DirectoryReader, Entry, StorageAdapter};
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const MAX_DISK: u64 = 1024 * 1024 * 1024;
const MAX_RECORDS: usize = 10_000;
static SMART_TRACE_ENABLED: OnceLock<bool> = OnceLock::new();
static PERFORMANCE_TRACE_ENABLED: OnceLock<bool> = OnceLock::new();
static SMART_LEVEL_TRACE_ENABLED: OnceLock<bool> = OnceLock::new();
static INTEGRITY_TRACE_ENABLED: OnceLock<bool> = OnceLock::new();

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

fn historical_identity_only_names(
    index: &Index,
    parent: &Path,
    entries: &[Entry],
    context: &storage::IdentityContext,
) -> std::collections::HashSet<std::ffi::OsString> {
    if context.reliability != storage::IdentityReliability::VolatileAcrossMounts
        || context.mount_session.is_none()
    {
        return std::collections::HashSet::new();
    }
    entries
        .iter()
        .filter(|entry| entry.kind == storage::EntryKind::Directory)
        .filter_map(|entry| {
            let old_id = index.find(&parent.join(&entry.name))?;
            let old = &index.nodes()[old_id as usize];
            let same_volume = old
                .identity
                .zip(entry.identity)
                .is_some_and(|(previous, current)| previous.volume == current.volume);
            (index.identity_epoch(old_id) == IDENTITY_EPOCH_HISTORICAL
                && old.modified_ns == entry.modified_ns
                && old.identity != entry.identity
                && same_volume)
                .then(|| entry.name.clone())
        })
        .collect()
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
    pub deep_ports: bool,
    identity_context: storage::IdentityContext,
    identity_epoch: u32,
    pub regenerated_legacy_cache: bool,
    base_bytes: u64,
    journal_bytes: u64,
    journal_replay_ms: u128,
    last_compaction: Option<u64>,
    path: PathBuf,
    _lock: Option<File>,
    end: u64,
    records: usize,
    poisoned: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CacheDiagnostics {
    pub base_bytes: u64,
    pub journal_bytes: u64,
    pub records: usize,
    pub replay_ms: u128,
    pub last_compaction: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheCompactionDecision {
    NotPersistent,
    InvalidSession,
    NoJournal,
    Ready,
}

impl CacheCompactionDecision {
    pub fn label(self) -> &'static str {
        match self {
            Self::NotPersistent => "sesión sin persistencia",
            Self::InvalidSession => "sesión inválida",
            Self::NoJournal => "sin journal que consolidar",
            Self::Ready => "hay modificaciones persistentes pendientes",
        }
    }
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
    StableUnsupportedEntries,
}

impl SmartCheckReason {
    pub fn label(self) -> &'static str {
        match self {
            Self::SurfaceCheck => "comprobación superficial",
            Self::ObservableChange => "cambio observable",
            Self::NewDirectory => "directorio nuevo",
            Self::IncompleteRecovery => "recuperación de rama incompleta",
            Self::StableUnsupportedEntries => "entradas no recorribles sin cambios",
        }
    }
}

impl Session {
    pub fn cache_diagnostics(&self) -> CacheDiagnostics {
        CacheDiagnostics {
            base_bytes: self.base_bytes,
            journal_bytes: self.journal_bytes,
            records: self.records,
            replay_ms: self.journal_replay_ms,
            last_compaction: self.last_compaction,
        }
    }

    pub fn automatic_compaction_decision(&self) -> CacheCompactionDecision {
        if !self.is_persistent() {
            return CacheCompactionDecision::NotPersistent;
        }
        if self.poisoned {
            return CacheCompactionDecision::InvalidSession;
        }
        if self.journal_bytes == 0 {
            return CacheCompactionDecision::NoJournal;
        }
        CacheCompactionDecision::Ready
    }

    pub fn automatic_compaction_due(&self) -> bool {
        self.automatic_compaction_decision() == CacheCompactionDecision::Ready
    }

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
        let refresh_started = Instant::now();
        let mut enumeration_us = 0u128;
        let mut reconciliation_us = 0u128;
        let mut snapshot_publish_us = 0u128;
        let mut snapshots_published = 0u64;
        let mut stats = SmartRefreshStats::default();
        smart_trace_event(
            "refresh_started",
            format_args!(
                "deep_ports={} root={}",
                self.deep_ports,
                self.scope.logical_root.display()
            ),
        );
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
            smart_trace_event(
                "reconciliation_started",
                format_args!(
                    "path={} recursive_new={} reason={}",
                    path.display(),
                    recursive_new,
                    initial_reason.label()
                ),
            );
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
                let aggregate_before = aggregate_trace_states(&self.index, &path);
                let update_started = Instant::now();
                self.update(&path, true, cancel, progress)?;
                reconciliation_us =
                    reconciliation_us.saturating_add(update_started.elapsed().as_micros());
                let aggregate_after = aggregate_trace_states(&self.index, &path);
                trace_aggregate_transition(&path, &aggregate_before, &aggregate_after);
                trace_aggregate_states("snapshot_ready", &path, &aggregate_after);
                smart_trace_event(
                    "snapshot_published",
                    format_args!(
                        "path={} reason={}",
                        path.display(),
                        SmartCheckReason::NewDirectory.label()
                    ),
                );
                let publish_started = Instant::now();
                publish(
                    Arc::clone(&self.index),
                    path.clone(),
                    SmartCheckReason::NewDirectory,
                );
                snapshot_publish_us =
                    snapshot_publish_us.saturating_add(publish_started.elapsed().as_micros());
                snapshots_published = snapshots_published.saturating_add(1);
                stats.entries_checked = stats.entries_checked.saturating_add(self.consulted);
                let scanned = progress.lock().unwrap_or_else(|e| e.into_inner());
                stats.directories_checked = stats
                    .directories_checked
                    .saturating_add(scanned.directories);
                drop(scanned);
                stats.written_bytes = stats.written_bytes.saturating_add(self.written_bytes);
                stats.directories_changed += 1;
                self.publish_smart_progress(
                    progress,
                    &stats,
                    &path,
                    SmartCheckReason::NewDirectory,
                );
                smart_trace(&path, SmartCheckReason::NewDirectory, check_started);
                smart_trace_event(
                    "reconciliation_finished",
                    format_args!(
                        "path={} result=complete reason={} directories_checked={} entries_checked={} written_bytes={}",
                        path.display(),
                        SmartCheckReason::NewDirectory.label(),
                        stats.directories_checked,
                        stats.entries_checked,
                        stats.written_bytes
                    ),
                );
                continue;
            }
            let was_incomplete = self
                .index
                .find(&path)
                .is_some_and(|id| !self.index.nodes()[id as usize].complete);
            let adapter = storage::open_root(&self.scope.logical_root)?;
            let observed_context = adapter.identity_context();
            if observed_context != self.identity_context {
                smart_trace_event(
                    "identity_context_changed",
                    format_args!(
                        "path={} old={:?} new={:?} historical_reassignment_disabled=true",
                        path.display(),
                        self.identity_context,
                        observed_context
                    ),
                );
                Arc::make_mut(&mut self.index).clear_identity_epochs();
                self.identity_context = observed_context;
            }
            let stamp = adapter
                .directory_stamp(&path)?
                .ok_or_else(|| io::Error::other("sin marca segura del directorio"))?;
            let enumerate_started = Instant::now();
            let mut reader = adapter.open_directory(&path)?;
            let mut current = Vec::new();
            while let Some(entry) = reader.next_entry()? {
                if cancel.load(Ordering::Acquire) {
                    return Err(cancelled());
                }
                current.push(normalized(entry));
            }
            enumeration_us = enumeration_us.saturating_add(enumerate_started.elapsed().as_micros());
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
                Arc::make_mut(&mut self.index)
                    .mark_child_directory_identities_current(&path, self.identity_epoch);
                if was_incomplete {
                    let untraversable = contains_stable_untraversable_entry(&current);
                    let own_incomplete = self
                        .index
                        .find(&path)
                        .is_some_and(|id| !self.index.nodes()[id as usize].own_complete);
                    if untraversable {
                        // These entries are deliberately not traversed. Replaying a
                        // shallow update rejects them and cannot make the branch
                        // complete, so retain its incomplete state and visit only
                        // independently recoverable child directories.
                    } else if own_incomplete {
                        let update_started = Instant::now();
                        self.update(&path, false, cancel, progress)?;
                        reconciliation_us =
                            reconciliation_us.saturating_add(update_started.elapsed().as_micros());
                        stats.written_bytes =
                            stats.written_bytes.saturating_add(self.written_bytes);
                        stats.directories_changed = stats.directories_changed.saturating_add(1);
                    }
                    let reason = if untraversable {
                        SmartCheckReason::StableUnsupportedEntries
                    } else {
                        SmartCheckReason::IncompleteRecovery
                    };
                    let publish_started = Instant::now();
                    publish(Arc::clone(&self.index), path.clone(), reason);
                    snapshot_publish_us =
                        snapshot_publish_us.saturating_add(publish_started.elapsed().as_micros());
                    snapshots_published = snapshots_published.saturating_add(1);
                    let state = aggregate_trace_states(&self.index, &path);
                    trace_aggregate_states("snapshot_ready", &path, &state);
                    smart_trace_event(
                        "snapshot_published",
                        format_args!("path={} reason={}", path.display(), reason.label()),
                    );
                    self.publish_smart_progress(progress, &stats, &path, reason);
                    smart_trace(&path, reason, check_started);
                    for entry in &current {
                        if entry.kind == storage::EntryKind::Directory {
                            let child = path.join(&entry.name);
                            if self
                                .index
                                .find(&child)
                                .is_some_and(|id| !self.index.nodes()[id as usize].complete)
                            {
                                smart_trace_event(
                                    "reconciliation_enqueued",
                                    format_args!(
                                        "path={} reason={}",
                                        child.display(),
                                        reason.label()
                                    ),
                                );
                                pending.push((child, false));
                            }
                        }
                    }
                    smart_trace_event(
                        "reconciliation_finished",
                        format_args!(
                            "path={} result=checked reason={} directories_checked={} entries_checked={} written_bytes={}",
                            path.display(),
                            reason.label(),
                            stats.directories_checked,
                            stats.entries_checked,
                            stats.written_bytes
                        ),
                    );
                } else {
                    self.publish_smart_progress(
                        progress,
                        &stats,
                        &path,
                        SmartCheckReason::SurfaceCheck,
                    );
                    smart_trace(&path, SmartCheckReason::SurfaceCheck, check_started);
                    smart_trace_event(
                        "reconciliation_finished",
                        format_args!(
                            "path={} result=unchanged reason={} directories_checked={} entries_checked={}",
                            path.display(),
                            SmartCheckReason::SurfaceCheck.label(),
                            stats.directories_checked,
                            stats.entries_checked
                        ),
                    );
                }
                continue;
            }
            progress
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .current_reason = SmartCheckReason::ObservableChange.label().into();
            let old_by_name: HashMap<_, _> = old.iter().map(|entry| (&entry.name, entry)).collect();
            let metadata_fields = if smart_trace_enabled() {
                smart_metadata_fields(&old, &current)
            } else {
                String::new()
            };
            let mut changed_dirs = Vec::new();
            let mut identity_only_dirs = std::collections::HashSet::new();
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
                        let child = path.join(&entry.name);
                        let old_id = self.index.find(&child);
                        let identity_only_safe = previous.identity != entry.identity
                            && previous.modified_ns == entry.modified_ns
                            && previous
                                .identity
                                .zip(entry.identity)
                                .is_some_and(|(old, new)| old.volume == new.volume)
                            && self.identity_context.reliability
                                == storage::IdentityReliability::VolatileAcrossMounts
                            && self.identity_context.mount_session.is_some()
                            && old_id.is_some_and(|id| {
                                self.index.identity_epoch(id) == IDENTITY_EPOCH_HISTORICAL
                                    && self.index.nodes()[id as usize].kind
                                        == storage::EntryKind::Directory
                            });
                        if identity_only_safe {
                            identity_only_dirs.insert(entry.name.clone());
                            smart_trace_event(
                                "historical_directory_identity_reassigned",
                                format_args!(
                                    "path={} previous={:?} current={:?} modified_ns={:?} policy=volatile_across_mounts aggregate_preserved=true",
                                    child.display(),
                                    previous.identity,
                                    entry.identity,
                                    entry.modified_ns
                                ),
                            );
                        } else {
                            changed_dirs.push(child);
                        }
                    }
                    None => new_dirs.push(path.join(&entry.name)),
                    Some(previous) if previous.kind != storage::EntryKind::Directory => {
                        new_dirs.push(path.join(&entry.name));
                    }
                    _ => {}
                }
            }
            let aggregate_before = aggregate_trace_states(&self.index, &path);
            smart_trace_event(
                "observable_change_detected",
                format_args!(
                    "path={} metadata_fields={}",
                    path.display(),
                    metadata_fields
                ),
            );
            let update_started = Instant::now();
            self.update_shallow_with_identity_policy(&path, &identity_only_dirs, cancel, progress)?;
            reconciliation_us =
                reconciliation_us.saturating_add(update_started.elapsed().as_micros());
            let aggregate_after = aggregate_trace_states(&self.index, &path);
            trace_aggregate_transition(&path, &aggregate_before, &aggregate_after);
            let publish_started = Instant::now();
            publish(
                Arc::clone(&self.index),
                path.clone(),
                SmartCheckReason::ObservableChange,
            );
            snapshot_publish_us =
                snapshot_publish_us.saturating_add(publish_started.elapsed().as_micros());
            snapshots_published = snapshots_published.saturating_add(1);
            trace_aggregate_states("snapshot_ready", &path, &aggregate_after);
            smart_trace_event(
                "snapshot_published",
                format_args!(
                    "path={} reason={}",
                    path.display(),
                    SmartCheckReason::ObservableChange.label()
                ),
            );
            stats.written_bytes = stats.written_bytes.saturating_add(self.written_bytes);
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
                        smart_trace_event(
                            "reconciliation_enqueued",
                            format_args!(
                                "path={} reason={}",
                                child.display(),
                                SmartCheckReason::IncompleteRecovery.label()
                            ),
                        );
                        pending.push((child, false));
                    }
                }
            }
            for child in new_dirs {
                smart_trace_event(
                    "reconciliation_enqueued",
                    format_args!(
                        "path={} reason={}",
                        child.display(),
                        SmartCheckReason::NewDirectory.label()
                    ),
                );
                pending.push((child, true));
            }
            for child in changed_dirs {
                smart_trace_event(
                    "reconciliation_enqueued",
                    format_args!(
                        "path={} reason={}",
                        child.display(),
                        SmartCheckReason::ObservableChange.label()
                    ),
                );
                pending.push((child, false));
            }
            smart_trace_event(
                "reconciliation_finished",
                format_args!(
                    "path={} result=updated reason={} directories_checked={} entries_checked={} written_bytes={}",
                    path.display(),
                    SmartCheckReason::ObservableChange.label(),
                    stats.directories_checked,
                    stats.entries_checked,
                    stats.written_bytes
                ),
            );
        }
        let final_aggregates = aggregate_trace_states(&self.index, Path::new(""));
        trace_aggregate_states("smart_final_snapshot", Path::new(""), &final_aggregates);
        smart_trace_event(
            "refresh_finished",
            format_args!(
                "result=complete directories_checked={} entries_checked={} directories_changed={} written_bytes={} aggregate_count={}",
                stats.directories_checked,
                stats.entries_checked,
                stats.directories_changed,
                stats.written_bytes,
                final_aggregates.len()
            ),
        );
        performance_trace_event(
            "smart_refresh_summary",
            format_args!(
                "result=complete total_us={} enumeration_us={enumeration_us} reconcile_update_us={reconciliation_us} snapshot_publish_us={snapshot_publish_us} directories={} entries={} changed_directories={} snapshots={} journal_bytes_written={} cache_load_ms={} journal_replay_ms={}",
                refresh_started.elapsed().as_micros(),
                stats.directories_checked,
                stats.entries_checked,
                stats.directories_changed,
                snapshots_published,
                stats.written_bytes,
                self.load_ms,
                self.journal_replay_ms
            ),
        );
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
        let previous_bytes = self.disk_bytes;
        let data = header(
            &self.scope,
            &self.index,
            self.last_full,
            self.last_verified,
            &self.issues,
            cancel,
        )?;
        let required_bytes = (data.len() as u64).saturating_add(32);
        let cache_directory = self
            .path
            .parent()
            .ok_or_else(|| io::Error::other("no se pudo determinar el directorio de caché"))?;
        let Some((_, free_bytes)) = storage::volume_capacity(cache_directory) else {
            return Err(io::Error::other(
                "no se pudo comprobar el espacio libre para compactar la caché",
            ));
        };
        if free_bytes < required_bytes {
            return Err(io::Error::other(format!(
                "espacio insuficiente para compactar la caché: se requieren {required_bytes} bytes y hay {free_bytes} disponibles"
            )));
        }
        let bytes = save_base(&self.path, &data, cancel)?;
        self.end = bytes;
        self.disk_bytes = bytes;
        self.written_bytes = bytes;
        self.base_bytes = bytes;
        self.journal_bytes = 0;
        self.journal_replay_ms = 0;
        let diagnostics_records = self.records;
        self.records = 0;
        self.recovered_tail = false;
        self.last_compaction = Some(now());
        performance_trace_event(
            "cache_compaction_summary",
            format_args!(
                "result=complete duration_us={} previous_bytes={previous_bytes} current_bytes={bytes} consolidated_records={diagnostics_records}",
                start.elapsed().as_micros()
            ),
        );
        trace_completion_scope("cache_compacted_base", &self.index, Path::new(""), 0);
        smart_trace_event(
            "cache_consolidated",
            format_args!("bytes={} previous_records={diagnostics_records}", bytes),
        );
        self.update_ms = start.elapsed().as_millis();
        self.consulted = 0;
        self.changes = Changes::default();
        Ok(())
    }
    pub fn is_persistent(&self) -> bool {
        self._lock.is_some()
    }

    pub fn ports_detail_view(
        &mut self,
        path: &Path,
        verify_surface: bool,
        cancel: &AtomicBool,
        progress: &Mutex<ScanProgress>,
    ) -> io::Result<Arc<Index>> {
        if !ports::is_installation_path(path) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "la ruta no es una instalación inmediata de Ports",
            ));
        }
        smart_trace_event(
            "ports_detail_started",
            format_args!(
                "installation={} verify_surface={} deep_ports={} base_identity={:p} cache_revision={}",
                path.display(),
                verify_surface,
                self.deep_ports,
                Arc::as_ptr(&self.index),
                self.records
            ),
        );
        smart_trace_ports_siblings("before_detail_composition", path, &self.index);
        ports::trace(
            path,
            if verify_surface {
                "detail_open mode=smart_surface_verified"
            } else if self.deep_ports {
                "detail_open mode=segment_or_scan"
            } else {
                "detail_open mode=temporary_scan"
            },
        );
        if verify_surface {
            let parent = path.parent().unwrap_or_else(|| Path::new(""));
            self.update(parent, false, cancel, progress)?;
        }
        let root = self
            .index
            .find(path)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "instalación Ports ausente"))?;
        let observed_context = storage::open_root(&self.scope.logical_root)?.identity_context();
        if observed_context != self.identity_context {
            smart_trace_event(
                "identity_context_changed",
                format_args!(
                    "path={} old={:?} new={:?} historical_segment_reuse_disabled=true",
                    path.display(),
                    self.identity_context,
                    observed_context
                ),
            );
            Arc::make_mut(&mut self.index).clear_identity_epochs();
            self.identity_context = observed_context;
        }
        let node = &self.index.nodes()[root as usize];
        let allow_historical_volatile_identity = self.identity_context.reliability
            == storage::IdentityReliability::VolatileAcrossMounts
            && self.identity_context.mount_session.is_some()
            && matches!(
                self.index.identity_epoch(root),
                IDENTITY_EPOCH_HISTORICAL | IDENTITY_EPOCH_REBOUND
            );
        let expected = ports::IdentityStamp {
            identity: node.identity,
            modified_ns: node.modified_ns,
            generation: node.aggregate_generation.unwrap_or(0),
        };
        let cache_directory = self
            .path
            .parent()
            .ok_or_else(|| io::Error::other("no se pudo determinar el directorio de caché"))?;
        // Smart detail openings must reconcile the actual subtree. A nested
        // change does not necessarily update the installation directory stamp,
        // so the secondary cache alone cannot prove freshness here.
        let mut detailed = if self.deep_ports && !verify_surface {
            let loaded = ports::load_segment(
                cache_directory,
                &self.scope,
                path,
                expected,
                allow_historical_volatile_identity,
                cancel,
            )?;
            smart_trace_event(
                "ports_segment_recovery",
                format_args!(
                    "installation={} result={} identity={:?} modified_ns={:?} generation={}",
                    path.display(),
                    if loaded.is_some() {
                        "loaded"
                    } else {
                        "unavailable_or_stale"
                    },
                    expected.identity,
                    expected.modified_ns,
                    expected.generation
                ),
            );
            loaded
        } else {
            None
        };
        if detailed.is_none() {
            ports::trace(path, "detail_scan_started");
            let adapter = storage::open_root(&self.scope.logical_root)?;
            let sub = Subtree {
                adapter,
                prefix: path.to_owned(),
            };
            let before = sub
                .directory_stamp(Path::new(""))?
                .ok_or_else(|| io::Error::other("no se pudo validar la instalación Ports"))?;
            let scan = scanner::scan(
                &sub,
                path.file_name().unwrap_or_default().to_owned(),
                ScanLimits::default(),
                cancel,
                progress,
            )?;
            if scan.status != ScanStatus::Complete || cancel.load(Ordering::Acquire) {
                return Err(io::Error::other(
                    "el detalle de Ports no se completó; el índice principal permanece disponible",
                ));
            }
            if sub.directory_stamp(Path::new(""))? != Some(before) {
                return Err(io::Error::other(
                    "la instalación Ports cambió durante la exploración detallada",
                ));
            }
            ports::trace(path, "detail_scan_complete");
            detailed = Some(scan.index);
            let generation = ports::next_generation();
            if self.deep_ports && self.is_persistent() {
                ports::save_segment(
                    cache_directory,
                    &self.scope,
                    path,
                    detailed.as_ref().expect("detail index just created"),
                    0,
                    ports::IdentityStamp {
                        identity: detailed.as_ref().unwrap().nodes()[0].identity,
                        modified_ns: detailed.as_ref().unwrap().nodes()[0].modified_ns,
                        generation,
                    },
                    cancel,
                )?;
                smart_trace_event(
                    "ports_segment_persisted",
                    format_args!(
                        "installation={} identity={:?} modified_ns={:?} generation={}",
                        path.display(),
                        detailed.as_ref().unwrap().nodes()[0].identity,
                        detailed.as_ref().unwrap().nodes()[0].modified_ns,
                        generation
                    ),
                );
            }
            self.persist_ports_aggregate(path, detailed.as_ref().unwrap(), generation, cancel)?;
        }
        let detailed = detailed.expect("detail index was loaded or scanned");
        let mut composite = self.index.as_ref().clone();
        composite.replace_branch(path, &detailed, now(), codec::MAX_NODES)?;
        let detail_root = composite.find(path);
        smart_trace_ports_siblings("after_detail_composition", path, &composite);
        smart_trace_event(
            "ports_detail_finished",
            format_args!(
                "installation={} result=complete logical={} allocated={:?} complete={} generation={:?} base_identity={:p} view_identity={:p} cache_revision={} detail_nodes={} view_nodes={}",
                path.display(),
                detail_root.map_or(0, |id| composite.nodes()[id as usize].logical),
                detail_root.and_then(|id| composite.nodes()[id as usize].allocated),
                detail_root.is_some_and(|id| composite.nodes()[id as usize].complete),
                detail_root.and_then(|id| composite.nodes()[id as usize].aggregate_generation),
                Arc::as_ptr(&self.index),
                &composite as *const Index,
                self.records,
                detailed.nodes().len(),
                composite.nodes().len()
            ),
        );
        Ok(Arc::new(composite))
    }

    fn persist_ports_aggregate(
        &mut self,
        path: &Path,
        detailed: &Index,
        generation: u64,
        cancel: &AtomicBool,
    ) -> io::Result<()> {
        if self.records >= MAX_RECORDS {
            return Err(io::Error::other("límite de diario; reconstruir con F"));
        }
        let at = now();
        let mut aggregate = detailed.clone();
        aggregate.aggregate_directory(Path::new(""), generation)?;
        let aggregate_before = aggregate_trace_states(&self.index, path);
        let mut data = vec![2];
        codec::put_u64(&mut data, (self.records + 1) as u64);
        codec::put_u64(&mut data, at);
        codec::put_path(&mut data, path)?;
        codec::put_tree(&mut data, &aggregate, 0, cancel)?;
        if data.len() > codec::MAX_FRAME || self.end + data.len() as u64 + 20 > MAX_DISK {
            return Err(io::Error::other("límite de caché; reconstruir con F"));
        }
        let changes = Arc::make_mut(&mut self.index).replace_branch(
            path,
            &aggregate,
            at,
            codec::MAX_NODES,
        )?;
        Arc::make_mut(&mut self.index)
            .mark_branch_directory_identities_current(path, self.identity_epoch);
        let aggregate_after = aggregate_trace_states(&self.index, path);
        trace_aggregate_transition(path, &aggregate_before, &aggregate_after);
        self.changes = changes;
        self.consulted = detailed.nodes().len() as u64;
        self.last_verified = Some(at);
        self.written_bytes = 0;
        if self.is_persistent() {
            let mut file = OpenOptions::new().write(true).open(&self.path)?;
            file.set_len(self.end)?;
            file.seek(std::io::SeekFrom::Start(self.end))?;
            let bytes = codec::write_frame(&mut file, &data)?;
            file.sync_all()?;
            self.end += bytes;
            self.disk_bytes = self.end;
            self.journal_bytes = self.journal_bytes.saturating_add(bytes);
            self.written_bytes = bytes;
            self.records += 1;
            self.recovered_tail = false;
            trace_aggregate_states("aggregate_persisted", path, &aggregate_after);
            trace_completion_scope("ports_aggregate_journal", &self.index, path, self.records);
            smart_trace_event(
                "ports_aggregate_persisted",
                format_args!(
                    "installation={} logical={} allocated={:?} complete={} generation={} journal_bytes={} records={}",
                    path.display(),
                    aggregate.nodes()[0].logical,
                    aggregate.nodes()[0].allocated,
                    aggregate.nodes()[0].complete,
                    generation,
                    self.journal_bytes,
                    self.records
                ),
            );
        }
        Ok(())
    }

    pub fn configure_deep_ports(
        &mut self,
        enabled: bool,
        cancel: &AtomicBool,
        progress: &Mutex<ScanProgress>,
    ) -> io::Result<u64> {
        if self.deep_ports == enabled {
            return Ok(0);
        }
        let Some(cache_directory) = self.path.parent() else {
            self.deep_ports = enabled;
            return Ok(0);
        };
        if enabled {
            self.deep_ports = true;
            let installations = ports::installation_paths(&self.index);
            let mut built = 0u64;
            for installation in installations {
                if cancel.load(Ordering::Acquire) {
                    return Err(cancelled());
                }
                let Some(id) = self.index.find(&installation) else {
                    continue;
                };
                if self.index.nodes()[id as usize]
                    .aggregate_generation
                    .is_none()
                {
                    continue;
                }
                let _view = self.ports_detail_view(&installation, false, cancel, progress)?;
                built = built.saturating_add(1);
            }
            Ok(built)
        } else {
            let removed = ports::remove_valid_segments_except(
                cache_directory,
                &self.scope,
                &std::collections::HashSet::new(),
            )?;
            self.deep_ports = false;
            Ok(removed as u64)
        }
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
        trace_completion_scope("stale_marker_memory", &self.index, path, self.records);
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
        self.journal_bytes = self.journal_bytes.saturating_add(bytes);
        self.written_bytes = bytes;
        self.records += 1;
        self.last_verified = Some(at);
        trace_completion_scope("stale_marker_journal", &self.index, path, self.records);
        Ok(())
    }
}

pub fn smart_trace_enabled() -> bool {
    *SMART_TRACE_ENABLED.get_or_init(|| {
        std::env::var_os("RETROTREE_SMART_TRACE").is_some()
            || *SMART_LEVEL_TRACE_ENABLED
                .get_or_init(|| std::env::var_os("RETROTREE_TRACE_SMART").is_some())
    })
}

pub fn integrity_trace_enabled() -> bool {
    *INTEGRITY_TRACE_ENABLED.get_or_init(|| {
        std::env::var_os("RETROTREE_SMART_TRACE").is_some()
            || std::env::var_os("RETROTREE_TRACE_INTEGRITY").is_some()
    })
}

pub fn performance_trace_enabled() -> bool {
    *PERFORMANCE_TRACE_ENABLED
        .get_or_init(|| std::env::var_os("RETROTREE_TRACE_PERFORMANCE").is_some())
}

/// Emit an opt-in Smart/cache diagnostic. The environment is checked once so
/// disabled tracing adds no per-directory formatting or allocation work.
pub fn smart_trace_event(stage: &str, detail: impl std::fmt::Display) {
    if smart_trace_enabled() {
        eprintln!("RETROTREE_SMART_TRACE stage={stage} {detail}");
    }
}

pub fn performance_trace_event(stage: &str, detail: impl std::fmt::Display) {
    if performance_trace_enabled() {
        eprintln!("RETROTREE_TRACE_PERFORMANCE stage={stage} {detail}");
    }
}

pub fn smart_trace_snapshot(stage: &str, path: &Path, index: &Index) {
    let states = aggregate_trace_states(index, path);
    trace_aggregate_states(stage, path, &states);
    smart_trace_event(stage, format_args!("path={}", path.display()));
}

pub fn smart_trace_ports_siblings(stage: &str, installation: &Path, index: &Index) {
    if !smart_trace_enabled() {
        return;
    }
    let parent = installation.parent().unwrap_or_else(|| Path::new(""));
    let Some(parent_id) = index.find(parent) else {
        smart_trace_event(
            "ports_sibling_state_unavailable",
            format_args!("stage={stage} parent={}", parent.display()),
        );
        return;
    };
    let mut sibling_count = 0usize;
    let mut child = index.nodes()[parent_id as usize].first_child;
    while child != crate::filesystem::index::NONE {
        let node = &index.nodes()[child as usize];
        if node.kind == storage::EntryKind::Directory {
            sibling_count += 1;
            smart_trace_event(
                "ports_sibling_state",
                format_args!(
                    "stage={stage} installation={} path={} complete={} own_complete={} logical={} allocated={:?} generation={:?} identity={:?}",
                    installation.display(),
                    parent.join(&node.name).display(),
                    node.complete,
                    node.own_complete,
                    node.logical,
                    node.allocated,
                    node.aggregate_generation,
                    node.identity
                ),
            );
        }
        child = node.next_sibling;
    }
    smart_trace_event(
        "ports_sibling_state_summary",
        format_args!(
            "stage={stage} installation={} parent={} sibling_count={sibling_count}",
            installation.display(),
            parent.display()
        ),
    );
}

fn trace_completion_scope(stage: &str, index: &Index, path: &Path, revision: usize) {
    if !integrity_trace_enabled() {
        return;
    }
    let Some(root) = index.find(path) else {
        smart_trace_event(
            "completion_scope_unavailable",
            format_args!("stage={stage} path={} revision={revision}", path.display()),
        );
        return;
    };
    let mut ids = vec![root];
    let mut cursor = index.nodes()[root as usize].first_child;
    while cursor != crate::filesystem::index::NONE {
        ids.push(cursor);
        cursor = index.nodes()[cursor as usize].next_sibling;
    }
    let mut position = 1;
    while position < ids.len() {
        let parent = ids[position];
        let mut child = index.nodes()[parent as usize].first_child;
        while child != crate::filesystem::index::NONE {
            ids.push(child);
            child = index.nodes()[child as usize].next_sibling;
        }
        position += 1;
    }
    let mut ancestor = index.nodes()[root as usize].parent;
    while ancestor != crate::filesystem::index::NONE {
        ids.push(ancestor);
        ancestor = index.nodes()[ancestor as usize].parent;
    }
    let mut incomplete_count = 0usize;
    for id in ids {
        let node = &index.nodes()[id as usize];
        if !node.complete {
            incomplete_count += 1;
            if incomplete_count <= 256 {
                smart_trace_event(
                    "completion_state_persisted_branch",
                    format_args!(
                        "stage={stage} revision={revision} path={} own_complete={} logical={} allocated={:?} generation={:?} identity={:?}",
                        index.relative_path(id).unwrap_or_default().display(),
                        node.own_complete,
                        node.logical,
                        node.allocated,
                        node.aggregate_generation,
                        node.identity
                    ),
                );
            }
        }
    }
    smart_trace_event(
        "completion_state_persisted",
        format_args!(
            "stage={stage} path={} revision={revision} incomplete_count={incomplete_count} sampled_count={}",
            path.display(),
            incomplete_count.min(256)
        ),
    );
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SmartAggregateTraceState {
    complete: bool,
    own_complete: bool,
    logical: u64,
    allocated: Option<u64>,
    generation: Option<u64>,
}

fn aggregate_trace_states(
    index: &Index,
    changed_path: &Path,
) -> Vec<(PathBuf, SmartAggregateTraceState)> {
    if !integrity_trace_enabled() {
        return Vec::new();
    }
    index
        .nodes()
        .iter()
        .enumerate()
        .filter_map(|(id, node)| {
            let path = index.relative_path(id as u32)?;
            if !ports::is_installation_path(&path)
                || !(changed_path.as_os_str().is_empty()
                    || path.starts_with(changed_path)
                    || changed_path.starts_with(&path))
            {
                return None;
            }
            Some((
                path,
                SmartAggregateTraceState {
                    complete: node.complete,
                    own_complete: node.own_complete,
                    logical: node.logical,
                    allocated: node.allocated,
                    generation: node.aggregate_generation,
                },
            ))
        })
        .collect()
}

fn trace_aggregate_states(
    stage: &str,
    trigger: &Path,
    states: &[(PathBuf, SmartAggregateTraceState)],
) {
    for (path, state) in states {
        smart_trace_event(
            stage,
            format_args!(
                "trigger={} installation={} complete={} own_complete={} logical={} allocated={:?} generation={:?}",
                trigger.display(),
                path.display(),
                state.complete,
                state.own_complete,
                state.logical,
                state.allocated,
                state.generation
            ),
        );
    }
}

fn trace_aggregate_transition(
    trigger: &Path,
    before: &[(PathBuf, SmartAggregateTraceState)],
    after: &[(PathBuf, SmartAggregateTraceState)],
) {
    if !smart_trace_enabled() {
        return;
    }
    for (path, previous) in before {
        let current = after
            .iter()
            .find(|(current_path, _)| current_path == path)
            .map(|(_, state)| *state);
        if current == Some(*previous) {
            continue;
        }
        smart_trace_event(
            "aggregate_transition",
            format_args!(
                "trigger={} installation={} before_complete={} before_own_complete={} before_logical={} before_allocated={:?} before_generation={:?} after={:?}",
                trigger.display(),
                path.display(),
                previous.complete,
                previous.own_complete,
                previous.logical,
                previous.allocated,
                previous.generation,
                current
            ),
        );
        if previous.generation.is_some() && current.is_some_and(|state| state.generation.is_none())
        {
            smart_trace_event(
                "aggregate_invalidated",
                format_args!(
                    "trigger={} installation={} previous_logical={} previous_allocated={:?} previous_generation={:?} current={:?}",
                    trigger.display(),
                    path.display(),
                    previous.logical,
                    previous.allocated,
                    previous.generation,
                    current
                ),
            );
        }
    }
    trace_aggregate_states("aggregate_after_update", trigger, after);
}

fn smart_metadata_fields(before: &[Entry], after: &[Entry]) -> String {
    let old: HashMap<_, _> = before.iter().map(|entry| (&entry.name, entry)).collect();
    let new: HashMap<_, _> = after.iter().map(|entry| (&entry.name, entry)).collect();
    let mut changes = Vec::new();
    for entry in after {
        match old.get(&entry.name) {
            None => changes.push(format!("{}:added", entry.name.to_string_lossy())),
            Some(previous) => {
                let mut fields = Vec::new();
                if previous.kind != entry.kind {
                    fields.push(format!("kind={:?}->{:?}", previous.kind, entry.kind));
                }
                if previous.identity != entry.identity {
                    fields.push(format!(
                        "identity={:?}->{:?}",
                        previous.identity, entry.identity
                    ));
                }
                if previous.modified_ns != entry.modified_ns {
                    fields.push(format!(
                        "modified_ns={:?}->{:?}",
                        previous.modified_ns, entry.modified_ns
                    ));
                }
                if previous.logical != entry.logical {
                    fields.push(format!(
                        "logical={:?}->{:?}",
                        previous.logical, entry.logical
                    ));
                }
                if previous.allocated != entry.allocated {
                    fields.push(format!(
                        "allocated={:?}->{:?}",
                        previous.allocated, entry.allocated
                    ));
                }
                if previous.links != entry.links {
                    fields.push(format!("links={:?}->{:?}", previous.links, entry.links));
                }
                if !fields.is_empty() {
                    changes.push(format!(
                        "{}:{}",
                        entry.name.to_string_lossy(),
                        fields.join("+")
                    ));
                }
            }
        }
    }
    for entry in before {
        if !new.contains_key(&entry.name) {
            changes.push(format!("{}:removed", entry.name.to_string_lossy()));
        }
    }
    let omitted = changes.len().saturating_sub(32);
    changes.truncate(32);
    if changes.is_empty() {
        "none".into()
    } else if omitted == 0 {
        changes.join(",")
    } else {
        format!("{},omitted={omitted}", changes.join(","))
    }
}

fn smart_trace(path: &Path, reason: SmartCheckReason, started: Instant) {
    if smart_trace_enabled() {
        smart_trace_event(
            "directory_checked",
            format_args!(
                "path={} reason={} duration_ms={}",
                path.display(),
                reason.label(),
                started.elapsed().as_millis()
            ),
        );
    }
}

fn contains_stable_untraversable_entry(entries: &[Entry]) -> bool {
    entries.iter().any(|entry| {
        matches!(
            entry.kind,
            storage::EntryKind::Boundary | storage::EntryKind::Unknown
        )
    })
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

fn save_atomic(
    path: &Path,
    magic: &[u8; 8],
    version: u32,
    data: &[u8],
    cancel: &AtomicBool,
) -> io::Result<u64> {
    let tmp = path.with_extension(format!("tmp-{}-{}", std::process::id(), now()));
    let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    let result = (|| {
        file.write_all(magic)?;
        file.write_all(&version.to_le_bytes())?;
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

fn save_base(path: &Path, data: &[u8], cancel: &AtomicBool) -> io::Result<u64> {
    save_atomic(path, codec::MAGIC, codec::VERSION, data, cancel)
}

/// Open a cache or build it on first use. Corruption requires an explicit rebuild.
pub fn open(
    root: &Path,
    cache_dir: &Path,
    rebuild: bool,
    cancel: &AtomicBool,
    progress: &Mutex<ScanProgress>,
) -> io::Result<Session> {
    open_with_options(root, cache_dir, rebuild, false, cancel, progress)
}

pub fn open_with_options(
    root: &Path,
    cache_dir: &Path,
    rebuild: bool,
    deep_ports: bool,
    cancel: &AtomicBool,
    progress: &Mutex<ScanProgress>,
) -> io::Result<Session> {
    let start = Instant::now();
    let requested_rebuild = rebuild;
    let mut rebuild = rebuild;
    let mut regenerated_legacy = false;
    crate::startup_trace::event("cache_open_enter", "");
    smart_trace_event(
        "cache_open_requested",
        format_args!("rebuild_requested={requested_rebuild} deep_ports={deep_ports}"),
    );
    if cancel.load(Ordering::Acquire) {
        return Err(cancelled());
    }
    let stage_started = Instant::now();
    let scope = match identity::identify(root) {
        Ok(scope) => scope,
        Err(error) => {
            smart_trace_event(
                "cache_bypassed",
                format_args!("reason=root_identity_unavailable error={error}"),
            );
            return scan_without_cache(root, error, cancel, progress);
        }
    };
    let identity_context = storage::open_root(root)
        .map(|adapter| adapter.identity_context())
        .unwrap_or_else(|_| storage::IdentityContext::unknown());
    crate::startup_trace::event(
        "cache_root_identity_complete",
        format_args!("duration_us={}", stage_started.elapsed().as_micros()),
    );
    let stage_started = Instant::now();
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
    crate::startup_trace::event(
        "cache_location_and_lock_complete",
        format_args!("duration_us={}", stage_started.elapsed().as_micros()),
    );
    if !rebuild && path.try_exists()? {
        smart_trace_event(
            "cache_candidate_found",
            format_args!("path={} requested_rebuild=false", path.display()),
        );
        let mut old_file = File::open(&path)?;
        let mut old_magic = [0; 8];
        if old_file.read_exact(&mut old_magic).is_ok() && &old_magic == b"RTCACHE3" {
            rebuild = true;
            regenerated_legacy = true;
            smart_trace_event(
                "cache_rebuild_scheduled",
                "reason=legacy_format format=RTCACHE3 supported_format=RTCACHE4",
            );
            progress
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .current_reason =
                "Regenerando caché incompatible. El primer escaneo puede tardar varios minutos."
                    .into();
            crate::startup_trace::event("legacy_cache_regeneration_started", "format=RTCACHE3");
        }
    }
    if rebuild || !path.try_exists()? {
        let reason = if regenerated_legacy {
            "legacy_format_rtcache3"
        } else if requested_rebuild {
            "explicit_rebuild_requested"
        } else {
            "cache_missing"
        };
        smart_trace_event(
            "cache_rebuild_started",
            format_args!("reason={reason} path={}", path.display()),
        );
        if reason == "cache_missing" {
            smart_trace_event("cache_missing", format_args!("path={}", path.display()));
        }
        crate::startup_trace::event(
            "cache_initial_scan_started",
            format_args!("rebuild={rebuild}"),
        );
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
        crate::startup_trace::event(
            "cache_initial_scan_complete",
            format_args!(
                "duration_ms={scan_ms} nodes={} status={:?}",
                result.index.nodes().len(),
                result.status
            ),
        );
        if result.status == ScanStatus::Cancelled || cancel.load(Ordering::Acquire) {
            smart_trace_event(
                "cache_rebuild_cancelled",
                format_args!("reason={reason} duration_ms={scan_ms}"),
            );
            return Err(cancelled());
        }
        if result.status != ScanStatus::Complete && path.try_exists()? {
            smart_trace_event(
                "cache_rebuild_rejected",
                format_args!(
                    "reason={reason} scan_status={:?} prior_cache_preserved=true",
                    result.status
                ),
            );
            return Err(io::Error::other(
                "escaneo parcial; se conserva la caché anterior",
            ));
        }
        if identity::identify(root)? != scope {
            return Err(io::Error::other("la raíz cambió durante el escaneo"));
        }
        let at = now();
        let mut index = result.index;
        index.mark_all_directory_identities_current(IDENTITY_EPOCH_CURRENT);
        if result.status == ScanStatus::Complete {
            let installations = ports::installation_paths(&index);
            for installation in &installations {
                let aggregate_before = aggregate_trace_states(&index, installation);
                let id = index
                    .find(installation)
                    .ok_or_else(|| io::Error::other("instalación Ports desapareció del escaneo"))?;
                let generation = ports::next_generation();
                if deep_ports {
                    let node = &index.nodes()[id as usize];
                    ports::save_segment(
                        &dir,
                        &scope,
                        installation,
                        &index,
                        id,
                        ports::IdentityStamp {
                            identity: node.identity,
                            modified_ns: node.modified_ns,
                            generation,
                        },
                        cancel,
                    )?;
                    smart_trace_event(
                        "ports_segment_persisted",
                        format_args!(
                            "installation={} identity={:?} modified_ns={:?} generation={}",
                            installation.display(),
                            node.identity,
                            node.modified_ns,
                            generation
                        ),
                    );
                }
                index.aggregate_directory(installation, generation)?;
                let aggregate_after = aggregate_trace_states(&index, installation);
                trace_aggregate_transition(installation, &aggregate_before, &aggregate_after);
                trace_aggregate_states("aggregate_computed", installation, &aggregate_after);
            }
            index.compact_storage();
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
        let persisted_aggregates = aggregate_trace_states(&index, Path::new(""));
        trace_aggregate_states("aggregates_persisted", Path::new(""), &persisted_aggregates);
        trace_completion_scope("base_rebuild", &index, Path::new(""), 0);
        smart_trace_event(
            "cache_base_persisted",
            format_args!(
                "origin=scan bytes={} aggregate_count={} deep_ports={}",
                bytes,
                persisted_aggregates.len(),
                deep_ports
            ),
        );
        if result.status == ScanStatus::Complete {
            let keep: std::collections::HashSet<_> = if deep_ports {
                ports::installation_paths(&index).into_iter().collect()
            } else {
                std::collections::HashSet::new()
            };
            ports::remove_valid_segments_except(&dir, &scope, &keep)?;
        }
        let save_ms = save_start.elapsed().as_millis();
        smart_trace_event(
            "cache_rebuild_finished",
            format_args!(
                "reason={reason} scan_status={:?} entries={} bytes={} duration_ms={scan_ms} save_ms={save_ms}",
                result.status, result.progress.entries, bytes
            ),
        );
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
            deep_ports,
            identity_context: identity_context.clone(),
            identity_epoch: IDENTITY_EPOCH_CURRENT,
            regenerated_legacy_cache: regenerated_legacy,
            path,
            _lock: Some(lock),
            end: bytes,
            records: 0,
            base_bytes: bytes,
            journal_bytes: 0,
            journal_replay_ms: 0,
            last_compaction: None,
            poisoned: false,
        });
    }
    let file = File::open(&path)?;
    let disk_bytes = file.metadata()?.len();
    if disk_bytes > MAX_DISK {
        smart_trace_event(
            "cache_rejected",
            format_args!("reason=size_limit disk_bytes={disk_bytes} max_bytes={MAX_DISK}"),
        );
        return Err(invalid());
    }
    let mut file = io::BufReader::with_capacity(64 * 1024, file);
    let mut magic = [0; 8];
    let mut version = [0; 4];
    if file.read_exact(&mut magic).is_err() {
        smart_trace_event("cache_rejected", "reason=truncated_magic");
        return Err(invalid());
    }
    if file.read_exact(&mut version).is_err() {
        smart_trace_event("cache_rejected", "reason=truncated_format_version");
        return Err(invalid());
    }
    let version = u32::from_le_bytes(version);
    if &magic != codec::MAGIC || !(1..=codec::VERSION).contains(&version) {
        smart_trace_event(
            "cache_rejected",
            format_args!(
                "reason=unsupported_header magic={:?} format_version={version} supported_magic={:?} max_format_version={}",
                String::from_utf8_lossy(&magic),
                String::from_utf8_lossy(codec::MAGIC),
                codec::VERSION
            ),
        );
        return Err(invalid());
    }
    let base_started = Instant::now();
    let base_result = codec::read_frame(&mut file, disk_bytes.saturating_sub(12), cancel, |d| {
        if d.byte()? != 0 || d.byte()? != if cfg!(windows) { 1 } else { 2 } {
            return Err(invalid());
        }
        if codec::get_scope(d)? != scope {
            smart_trace_event("cache_rejected", "reason=scope_identity_mismatch");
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
    });
    let base_frame = match base_result {
        Ok(Some(frame)) => frame,
        Ok(None) => {
            smart_trace_event("cache_rejected", "reason=missing_base_frame");
            return Err(invalid());
        }
        Err(error) => {
            if error.kind() != io::ErrorKind::Interrupted {
                smart_trace_event(
                    "cache_rejected",
                    format_args!(
                        "reason=base_deserialization error_kind={:?} error={error}",
                        error.kind()
                    ),
                );
            }
            return Err(error);
        }
    };
    let ((mut index, full, base_verified, issues), base_bytes) = base_frame;
    crate::startup_trace::event(
        "cache_base_decode_complete",
        format_args!(
            "duration_us={} nodes={} base_bytes={base_bytes}",
            base_started.elapsed().as_micros(),
            index.nodes().len()
        ),
    );
    let aggregates_before_replay = aggregate_trace_states(&index, Path::new(""));
    let mut end = 12 + base_bytes;
    let mut records = 0;
    let mut verified = base_verified;
    let base_storage_bytes = 12u64 + base_bytes;
    let journal_started = Instant::now();
    let recovered = loop {
        if cancel.load(Ordering::Acquire) {
            return Err(cancelled());
        }
        let mut replayed_path = PathBuf::new();
        let mut replayed_tag = 0u8;
        let frame_result =
            codec::read_frame(&mut file, disk_bytes.saturating_sub(end), cancel, |d| {
                if records >= MAX_RECORDS {
                    return Err(invalid());
                }
                let tag = d.byte()?;
                replayed_tag = tag;
                if d.u64()? != (records + 1) as u64 {
                    return Err(invalid());
                }
                let at = d.u64()?;
                let branch = codec::get_path(d)?;
                replayed_path = branch.clone();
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
                        let historical_identity_only = historical_identity_only_names(
                            &index,
                            &branch,
                            &entries,
                            &identity_context,
                        );
                        index
                            .refresh_listing_preserving_identity_only_changes(
                                &branch,
                                &entries,
                                at,
                                codec::MAX_NODES,
                                &historical_identity_only,
                                IDENTITY_EPOCH_CURRENT,
                            )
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
                            let historical_identity_only = historical_identity_only_names(
                                &index,
                                &branch,
                                &updates,
                                &identity_context,
                            );
                            index
                                .apply_small_delta_preserving_identity_only_changes(
                                    &branch,
                                    &names,
                                    &updates,
                                    at,
                                    &historical_identity_only,
                                    IDENTITY_EPOCH_CURRENT,
                                )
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
                            let entries: Vec<_> = entries.into_values().collect();
                            let historical_identity_only = historical_identity_only_names(
                                &index,
                                &branch,
                                &entries,
                                &identity_context,
                            );
                            index
                                .refresh_listing_preserving_identity_only_changes(
                                    &branch,
                                    &entries,
                                    at,
                                    codec::MAX_NODES,
                                    &historical_identity_only,
                                    IDENTITY_EPOCH_CURRENT,
                                )
                                .map_err(|_| invalid())?;
                        }
                    }
                    4 => index.invalidate(&branch),
                    _ => return Err(invalid()),
                }
                Ok(at)
            });
        let journal_frame = match frame_result {
            Ok(frame) => frame,
            Err(error) => {
                if error.kind() != io::ErrorKind::Interrupted {
                    smart_trace_event(
                        "cache_journal_replay_failed",
                        format_args!(
                            "record={} error_kind={:?} error={error}",
                            records + 1,
                            error.kind()
                        ),
                    );
                }
                return Err(error);
            }
        };
        let Some((at, frame_bytes)) = journal_frame else {
            break disk_bytes != end;
        };
        records += 1;
        verified = Some(at);
        end += frame_bytes;
        smart_trace_event(
            "cache_journal_record_replayed",
            format_args!(
                "record={records} kind={replayed_tag} path={} end_offset={end}",
                replayed_path.display()
            ),
        );
        trace_completion_scope("journal_record_replayed", &index, &replayed_path, records);
    };
    let journal_replay_us = journal_started.elapsed().as_micros();
    smart_trace_event(
        "cache_accepted",
        format_args!(
            "format=RTCACHE4 format_version={version} base_bytes={base_storage_bytes} journal_bytes={} records={records} recovered_tail={recovered} node_count={} scope_identity=matched",
            disk_bytes.saturating_sub(base_storage_bytes),
            index.nodes().len()
        ),
    );
    crate::startup_trace::event(
        "cache_journal_replay_complete",
        format_args!(
            "duration_us={} records={records} journal_bytes={} recovered_tail={recovered}",
            journal_replay_us,
            disk_bytes.saturating_sub(12 + base_bytes)
        ),
    );
    let aggregates_after_replay = aggregate_trace_states(&index, Path::new(""));
    trace_aggregate_transition(
        Path::new(""),
        &aggregates_before_replay,
        &aggregates_after_replay,
    );
    trace_aggregate_states(
        "aggregates_recovered",
        Path::new(""),
        &aggregates_after_replay,
    );
    trace_completion_scope("base_and_journal_replay", &index, Path::new(""), records);
    smart_trace_event(
        "cache_recovery_finished",
        format_args!(
            "base_bytes={} journal_bytes={} records={} recovered_tail={} aggregate_count={}",
            base_storage_bytes,
            disk_bytes.saturating_sub(base_storage_bytes),
            records,
            recovered,
            aggregates_after_replay.len()
        ),
    );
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
        deep_ports,
        identity_context,
        identity_epoch: IDENTITY_EPOCH_CURRENT,
        regenerated_legacy_cache: false,
        base_bytes: base_storage_bytes,
        journal_bytes: disk_bytes.saturating_sub(base_storage_bytes),
        journal_replay_ms: journal_replay_us / 1000,
        last_compaction: None,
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
    crate::startup_trace::event("cache_scan_without_persistence_started", "");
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
    index.mark_all_directory_identities_current(IDENTITY_EPOCH_CURRENT);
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
        deep_ports: false,
        identity_context: adapter.identity_context(),
        identity_epoch: IDENTITY_EPOCH_CURRENT,
        regenerated_legacy_cache: false,
        base_bytes: 0,
        journal_bytes: 0,
        journal_replay_ms: 0,
        last_compaction: None,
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
        let installation = ports::installation_root(path).filter(|installation| {
            self.index.find(installation).is_some_and(|id| {
                self.index.nodes()[id as usize]
                    .aggregate_generation
                    .is_some()
            })
        });
        let result = if let Some(installation) = installation {
            let parent = installation.parent().unwrap_or_else(|| Path::new(""));
            self.update_inner(
                parent,
                false,
                cancel,
                progress,
                &std::collections::HashSet::new(),
            )
            .and_then(|()| {
                self.update_inner(
                    &installation,
                    true,
                    cancel,
                    progress,
                    &std::collections::HashSet::new(),
                )
            })
        } else {
            self.update_inner(
                path,
                recursive,
                cancel,
                progress,
                &std::collections::HashSet::new(),
            )
        };
        if result.is_err() {
            self.poisoned = true;
            Arc::make_mut(&mut self.index).invalidate(Path::new(""));
        }
        result
    }

    fn update_shallow_with_identity_policy(
        &mut self,
        path: &Path,
        historical_identity_only: &std::collections::HashSet<std::ffi::OsString>,
        cancel: &AtomicBool,
        progress: &Mutex<ScanProgress>,
    ) -> io::Result<()> {
        if self.poisoned {
            return Err(io::Error::other("sesión inválida; volver a cargar"));
        }
        let result = self.update_inner(path, false, cancel, progress, historical_identity_only);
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
        historical_identity_only: &std::collections::HashSet<std::ffi::OsString>,
    ) -> io::Result<()> {
        let start = Instant::now();
        let mut enumeration_us = 0u128;
        let mut index_update_us = 0u128;
        let mut serialization_us = 0u128;
        let mut write_us = 0u128;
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
        let (entries, mut tree, consulted) = if recursive {
            let sub = Subtree {
                adapter,
                prefix: path.to_owned(),
            };
            let scan_started = Instant::now();
            let result = scanner::scan(
                &sub,
                path.file_name().unwrap_or_default().to_owned(),
                ScanLimits::default(),
                cancel,
                progress,
            )?;
            enumeration_us = enumeration_us.saturating_add(scan_started.elapsed().as_micros());
            if result.status != ScanStatus::Complete {
                return Err(io::Error::other(
                    "rama incompleta o cancelada; se conserva la caché",
                ));
            }
            if sub.directory_stamp(Path::new(""))? != Some(stamp) {
                return Err(io::Error::other("la rama cambió durante la lectura"));
            }
            (Vec::new(), Some(result.index), result.progress.entries)
        } else {
            let listing_started = Instant::now();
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
            enumeration_us = enumeration_us.saturating_add(listing_started.elapsed().as_micros());
            let encode_started = Instant::now();
            put_delta(&mut data, &self.index, path, &entries)?;
            serialization_us =
                serialization_us.saturating_add(encode_started.elapsed().as_micros());
            let n = entries.len() as u64;
            (entries, None, n)
        };
        if ports::is_installation_path(path)
            && let Some(branch) = tree.as_mut()
        {
            self.index
                .find(path)
                .ok_or_else(|| io::Error::other("instalación Ports no está indexada"))?;
            let scanned_root = &branch.nodes()[0];
            let identity = scanned_root.identity;
            let modified_ns = scanned_root.modified_ns;
            let generation = ports::next_generation();
            if self.deep_ports {
                ports::save_segment(
                    self.path.parent().ok_or_else(|| {
                        io::Error::other("no se pudo determinar el directorio de caché")
                    })?,
                    &self.scope,
                    path,
                    branch,
                    0,
                    ports::IdentityStamp {
                        identity,
                        modified_ns,
                        generation,
                    },
                    cancel,
                )?;
                smart_trace_event(
                    "ports_segment_persisted",
                    format_args!(
                        "installation={} identity={identity:?} modified_ns={modified_ns:?} generation={generation}",
                        path.display()
                    ),
                );
            }
            branch.aggregate_directory(Path::new(""), generation)?;
        }
        if let Some(branch) = &tree {
            let encode_started = Instant::now();
            codec::put_tree(&mut data, branch, 0, cancel)?;
            serialization_us =
                serialization_us.saturating_add(encode_started.elapsed().as_micros());
        }
        if cancel.load(Ordering::Acquire) {
            return Err(cancelled());
        }
        if data.len() > codec::MAX_FRAME || self.end + data.len() as u64 + 20 > MAX_DISK {
            return Err(io::Error::other("límite de caché; reconstruir con F"));
        }
        // Validate on the live index before appending. Any write failure invalidates
        // the session, which the caller must discard.
        let aggregate_before = aggregate_trace_states(&self.index, path);
        let apply_started = Instant::now();
        let mut changes = if let Some(tree) = tree {
            Arc::make_mut(&mut self.index).replace_branch(path, &tree, at, codec::MAX_NODES)?
        } else {
            Arc::make_mut(&mut self.index).refresh_listing_preserving_identity_only_changes(
                path,
                &entries,
                at,
                codec::MAX_NODES,
                historical_identity_only,
                self.identity_epoch,
            )?
        };
        index_update_us = index_update_us.saturating_add(apply_started.elapsed().as_micros());
        if recursive {
            Arc::make_mut(&mut self.index)
                .mark_branch_directory_identities_current(path, self.identity_epoch);
        }
        let aggregate_after = aggregate_trace_states(&self.index, path);
        trace_aggregate_transition(path, &aggregate_before, &aggregate_after);
        if let Some(id) = self.index.find(path)
            && self.index.nodes()[id as usize]
                .aggregate_generation
                .is_some()
            && changes.modified == 0
        {
            changes.modified = 1;
        }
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
            let write_started = Instant::now();
            let mut file = OpenOptions::new().write(true).open(&self.path)?;
            file.set_len(self.end)?;
            use std::io::SeekFrom;
            file.seek(SeekFrom::Start(self.end))?;
            let bytes = codec::write_frame(&mut file, &data)?;
            file.sync_all()?;
            self.end += bytes;
            self.disk_bytes = self.end;
            self.journal_bytes = self.journal_bytes.saturating_add(bytes);
            self.written_bytes = bytes;
            self.records += 1;
            self.recovered_tail = false;
            write_us = write_us.saturating_add(write_started.elapsed().as_micros());
            trace_aggregate_states("aggregate_journal_persisted", path, &aggregate_after);
            trace_completion_scope("index_update_journal", &self.index, path, self.records);
            smart_trace_event(
                "index_update_persisted",
                format_args!(
                    "path={} recursive={} journal_bytes={} records={} changes_added={} changes_removed={} changes_modified={}",
                    path.display(),
                    recursive,
                    self.journal_bytes,
                    self.records,
                    changes.added,
                    changes.removed,
                    changes.modified
                ),
            );
        } else {
            trace_aggregate_states("aggregate_memory_updated", path, &aggregate_after);
        }
        if path == Path::new("")
            || self.index.find(path).is_some_and(|id| {
                self.index.nodes()[id as usize]
                    .name
                    .to_string_lossy()
                    .eq_ignore_ascii_case("ports")
            })
        {
            let keep: std::collections::HashSet<_> = if self.deep_ports {
                ports::installation_paths(&self.index)
                    .into_iter()
                    .filter(|installation| {
                        self.index.find(installation).is_some_and(|id| {
                            self.index.nodes()[id as usize]
                                .aggregate_generation
                                .is_some()
                        })
                    })
                    .collect()
            } else {
                std::collections::HashSet::new()
            };
            if let Some(cache_directory) = self.path.parent() {
                ports::remove_valid_segments_except(cache_directory, &self.scope, &keep)?;
            }
        }
        self.update_ms = start.elapsed().as_millis();
        performance_trace_event(
            "index_update_summary",
            format_args!(
                "path={} recursive={recursive} total_us={} enumeration_us={enumeration_us} index_apply_and_aggregate_us={index_update_us} serialization_us={serialization_us} write_sync_us={write_us} entries={consulted} added={} removed={} modified={} bytes_written={}",
                path.display(),
                start.elapsed().as_micros(),
                changes.added,
                changes.removed,
                changes.modified,
                self.written_bytes
            ),
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn historical_identity_policy_requires_volatile_context_and_matching_other_metadata() {
        let mut index = Index::new("root".into());
        let old = Entry {
            name: "ports".into(),
            kind: storage::EntryKind::Directory,
            logical: None,
            allocated: None,
            identity: Some(storage::FileIdentity {
                volume: 3,
                file: 10,
            }),
            links: None,
            modified_ns: Some(100),
        };
        index.refresh_listing(Path::new(""), &[old], 1, 20).unwrap();
        let current = Entry {
            identity: Some(storage::FileIdentity {
                volume: 3,
                file: 27,
            }),
            ..index.observed_entry(Path::new("ports")).unwrap()
        };
        let volatile = storage::IdentityContext {
            reliability: storage::IdentityReliability::VolatileAcrossMounts,
            mount_session: Some(storage::MountSessionToken {
                process_epoch: 1,
                boot_id: "test".into(),
                mount_namespace_device: 1,
                mount_namespace_inode: 2,
                mount_id: 3,
                device: 3,
            }),
        };
        let approved = historical_identity_only_names(
            &index,
            Path::new(""),
            std::slice::from_ref(&current),
            &volatile,
        );
        assert_eq!(approved, [std::ffi::OsString::from("ports")].into());

        let persistent = storage::IdentityContext {
            reliability: storage::IdentityReliability::Persistent,
            ..volatile.clone()
        };
        assert!(
            historical_identity_only_names(
                &index,
                Path::new(""),
                std::slice::from_ref(&current),
                &persistent,
            )
            .is_empty()
        );
        let different_volume = Entry {
            identity: Some(storage::FileIdentity {
                volume: 4,
                file: 27,
            }),
            ..current.clone()
        };
        assert!(
            historical_identity_only_names(&index, Path::new(""), &[different_volume], &volatile,)
                .is_empty()
        );
        let changed_metadata = Entry {
            modified_ns: Some(101),
            ..current
        };
        assert!(
            historical_identity_only_names(&index, Path::new(""), &[changed_metadata], &volatile,)
                .is_empty()
        );
    }

    #[test]
    fn smart_trace_metadata_fields_identify_the_observable_change() {
        let before = Entry {
            name: "game".into(),
            kind: storage::EntryKind::Directory,
            logical: Some(0),
            allocated: Some(0),
            identity: Some(storage::FileIdentity { volume: 1, file: 2 }),
            links: None,
            modified_ns: Some(10),
        };
        let after = Entry {
            modified_ns: Some(11),
            ..before.clone()
        };
        let fields = smart_metadata_fields(&[before], &[after]);
        assert_eq!(fields, "game:modified_ns=Some(10)->Some(11)");
    }

    #[test]
    fn stable_boundary_and_unknown_entries_are_not_retried_as_mutable_listings() {
        let entry = |name: &str, kind| Entry {
            name: name.into(),
            kind,
            logical: None,
            allocated: None,
            identity: None,
            links: None,
            modified_ns: None,
        };
        assert!(contains_stable_untraversable_entry(&[entry(
            "mount",
            storage::EntryKind::Boundary
        )]));
        assert!(contains_stable_untraversable_entry(&[entry(
            "unknown",
            storage::EntryKind::Unknown
        )]));
        assert!(!contains_stable_untraversable_entry(&[entry(
            "link",
            storage::EntryKind::Link
        )]));
    }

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
    fn compaction_preserves_incomplete_state_and_clears_journal() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "retrotree-compact-test-{}-{nonce}",
            std::process::id()
        ));
        let root = dir.join("root");
        let cache_path = dir.join("cache");
        fs::create_dir_all(root.join("branch")).unwrap();
        fs::write(root.join("branch/game.rom"), b"fixture").unwrap();
        let progress = Mutex::new(ScanProgress::default());
        let cancel = AtomicBool::new(false);
        let mut session = open(&root, &cache_path, false, &cancel, &progress).unwrap();
        session.mark_stale(Path::new("branch")).unwrap();
        let branch = session.index.find(Path::new("branch")).unwrap();
        assert!(!session.index.nodes()[branch as usize].complete);
        assert!(session.cache_diagnostics().journal_bytes > 0);

        session.compact(&cancel).unwrap();
        let diagnostics = session.cache_diagnostics();
        assert_eq!(diagnostics.journal_bytes, 0);
        assert_eq!(diagnostics.records, 0);
        assert!(diagnostics.last_compaction.is_some());
        assert!(!session.index.nodes()[branch as usize].complete);
        drop(session);

        let reopened = open(&root, &cache_path, false, &cancel, &progress).unwrap();
        let branch = reopened.index.find(Path::new("branch")).unwrap();
        assert!(!reopened.index.nodes()[branch as usize].complete);
        assert_eq!(reopened.cache_diagnostics().journal_bytes, 0);
        drop(reopened);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn compaction_preserves_ports_aggregate_sizes_and_completion_in_both_modes() {
        use std::collections::BTreeMap;

        fn semantic(index: &Index) -> BTreeMap<PathBuf, (u64, Option<u64>, bool, bool, bool)> {
            index
                .nodes()
                .iter()
                .enumerate()
                .filter_map(|(id, node)| {
                    let path = index.relative_path(id as u32)?;
                    Some((
                        path,
                        (
                            node.logical,
                            node.allocated,
                            node.complete,
                            node.own_complete,
                            node.aggregate_generation.is_some(),
                        ),
                    ))
                })
                .collect()
        }

        for deep_ports in [false, true] {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let dir = std::env::temp_dir().join(format!(
                "retrotree-compact-ports-{}-{nonce}-{deep_ports}",
                std::process::id()
            ));
            let root = dir.join("root");
            let cache_path = dir.join("cache");
            fs::create_dir_all(root.join("ports/game/left")).unwrap();
            fs::create_dir_all(root.join("ports/game/right")).unwrap();
            fs::create_dir_all(root.join("sibling")).unwrap();
            fs::write(root.join("ports/game/left/four.bin"), [1; 4]).unwrap();
            fs::write(root.join("ports/game/right/eight.bin"), [2; 8]).unwrap();
            fs::write(root.join("sibling/keep.bin"), [3; 3]).unwrap();
            let cancel = AtomicBool::new(false);
            let progress = Mutex::new(ScanProgress::default());
            let mut session =
                open_with_options(&root, &cache_path, false, deep_ports, &cancel, &progress)
                    .unwrap();
            let aggregate = session.index.find(Path::new("ports/game")).unwrap();
            assert_eq!(session.index.nodes()[aggregate as usize].logical, 12);
            assert!(
                session.index.nodes()[aggregate as usize]
                    .aggregate_generation
                    .is_some()
            );

            session.mark_stale(Path::new("sibling")).unwrap();
            let before = semantic(&session.index);
            assert!(session.cache_diagnostics().journal_bytes > 0);
            session.compact(&cancel).unwrap();
            assert_eq!(semantic(&session.index), before);
            assert_eq!(session.cache_diagnostics().journal_bytes, 0);
            drop(session);

            let reopened =
                open_with_options(&root, &cache_path, false, deep_ports, &cancel, &progress)
                    .unwrap();
            assert_eq!(semantic(&reopened.index), before);
            let aggregate = reopened.index.find(Path::new("ports/game")).unwrap();
            assert_eq!(reopened.index.nodes()[aggregate as usize].logical, 12);
            drop(reopened);
            let _ = fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn smart_ports_aggregate_reconciles_direct_file_change_across_reopen_and_compaction() {
        const MIB: usize = 1024 * 1024;
        const EXPECTED_LOGICAL: u64 = 28 * MIB as u64;

        fn create_sized_file(path: &Path, mebibytes: usize) {
            fs::write(path, vec![0x5a; mebibytes * MIB]).unwrap();
        }

        fn allocated_bytes(paths: &[PathBuf]) -> Option<u64> {
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                Some(
                    paths
                        .iter()
                        .map(|path| fs::metadata(path).unwrap().blocks() * 512)
                        .sum(),
                )
            }
            #[cfg(not(unix))]
            {
                let _ = paths;
                None
            }
        }

        fn assert_aggregate(
            session: &Session,
            path: &Path,
            expected: u64,
            expected_allocated: Option<u64>,
        ) {
            let id = session
                .index
                .find(path)
                .expect("Ports installation is indexed");
            let node = &session.index.nodes()[id as usize];
            assert_eq!(node.logical, expected, "logical aggregate at {path:?}");
            assert_eq!(
                node.allocated, expected_allocated,
                "allocated aggregate at {path:?}"
            );
            assert!(node.complete, "aggregate remains incomplete at {path:?}");
            assert!(node.own_complete, "own listing is incomplete at {path:?}");
        }

        for deep_ports in [false, true] {
            for compact_between_steps in [false, true] {
                let nonce = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos();
                let dir = std::env::temp_dir().join(format!(
                    "retrotree-smart-ports-aggregate-{}-{nonce}-{deep_ports}-{compact_between_steps}",
                    std::process::id()
                ));
                let root = dir.join("root");
                let cache_path = dir.join("cache");
                let install = Path::new("ports/RetroTree_TEST_PORT");
                fs::create_dir_all(root.join("ports")).unwrap();
                let cancel = AtomicBool::new(false);
                let progress = Mutex::new(ScanProgress::default());

                // The initial full scan knows Ports but not the fictional install.
                let mut session =
                    open_with_options(&root, &cache_path, false, deep_ports, &cancel, &progress)
                        .unwrap();
                fs::create_dir_all(root.join("ports/RetroTree_TEST_PORT/left")).unwrap();
                fs::create_dir_all(root.join("ports/RetroTree_TEST_PORT/right")).unwrap();
                create_sized_file(&root.join("ports/RetroTree_TEST_PORT/left/four.bin"), 4);
                create_sized_file(&root.join("ports/RetroTree_TEST_PORT/right/eight.bin"), 8);
                let first_allocated = allocated_bytes(&[
                    root.join("ports/RetroTree_TEST_PORT/left/four.bin"),
                    root.join("ports/RetroTree_TEST_PORT/right/eight.bin"),
                ]);
                std::thread::sleep(std::time::Duration::from_millis(20));

                let discovered = session.smart_refresh(&cancel, &progress).unwrap();
                assert!(discovered.directories_changed > 0);
                assert_aggregate(&session, install, (12 * MIB) as u64, first_allocated);
                assert!(session.automatic_compaction_due());
                if compact_between_steps {
                    session.compact(&cancel).unwrap();
                    assert!(!session.automatic_compaction_due());
                }
                drop(session);

                // Reopen is the persistence boundary from the physical test.
                let mut session =
                    open_with_options(&root, &cache_path, false, deep_ports, &cancel, &progress)
                        .unwrap();
                assert_aggregate(&session, install, (12 * MIB) as u64, first_allocated);
                create_sized_file(
                    &root.join("ports/RetroTree_TEST_PORT/direct-sixteen.bin"),
                    16,
                );
                let final_allocated = allocated_bytes(&[
                    root.join("ports/RetroTree_TEST_PORT/left/four.bin"),
                    root.join("ports/RetroTree_TEST_PORT/right/eight.bin"),
                    root.join("ports/RetroTree_TEST_PORT/direct-sixteen.bin"),
                ]);

                // Force an observable parent listing change so Smart reaches the
                // installation's changed stamp, matching the recorded root/Ports
                // observations without relying on filesystem timestamp granularity.
                let marker = root.join("ports/.retrotree-test-marker");
                fs::write(&marker, b"temporary").unwrap();
                fs::remove_file(marker).unwrap();
                std::thread::sleep(std::time::Duration::from_millis(20));

                let mut published = Vec::new();
                let refreshed = session
                    .smart_refresh_with_snapshot(
                        &cancel,
                        &progress,
                        &mut |index, changed_path, reason| {
                            let state = index.find(install).map(|id| {
                                let node = &index.nodes()[id as usize];
                                (
                                    node.logical,
                                    node.allocated,
                                    node.complete,
                                    node.own_complete,
                                )
                            });
                            published.push((changed_path, reason, state));
                        },
                    )
                    .unwrap();
                assert!(refreshed.directories_checked >= 3);
                assert!(refreshed.directories_changed > 0);
                assert_aggregate(&session, install, EXPECTED_LOGICAL, final_allocated);
                assert!(session.automatic_compaction_due());
                assert!(published.iter().any(|(path, reason, _)| {
                    path == install && *reason == SmartCheckReason::ObservableChange
                }));
                assert!(
                    published.iter().any(|(path, _, state)| {
                        path == install
                            && state.is_some_and(|(logical, _, complete, _)| {
                                logical == (16 * MIB) as u64 && !complete
                            })
                    }),
                    "Smart did not publish the expected incomplete intermediate aggregate"
                );
                assert!(published.iter().any(|(path, _, state)| {
                    path == Path::new("ports/RetroTree_TEST_PORT/left") && state.is_some()
                }));
                assert!(published.iter().any(|(path, _, state)| {
                    path == Path::new("ports/RetroTree_TEST_PORT/right") && state.is_some()
                }));

                if compact_between_steps {
                    session.compact(&cancel).unwrap();
                    assert!(!session.automatic_compaction_due());
                }
                drop(session);

                let mut reopened =
                    open_with_options(&root, &cache_path, false, deep_ports, &cancel, &progress)
                        .unwrap();
                assert_aggregate(&reopened, install, EXPECTED_LOGICAL, final_allocated);

                // Loading the detailed view represents entering the installation
                // and its child directories. It must not lose the main aggregate.
                let detail = reopened
                    .ports_detail_view(install, false, &cancel, &progress)
                    .unwrap();
                assert_eq!(
                    detail.nodes()[detail.find(install).unwrap() as usize].logical,
                    EXPECTED_LOGICAL
                );
                for child in ["left", "right"] {
                    assert!(
                        detail
                            .find(&install.join(child))
                            .is_some_and(|id| detail.nodes()[id as usize].complete)
                    );
                }
                assert_aggregate(&reopened, install, EXPECTED_LOGICAL, final_allocated);
                drop(reopened);
                let _ = fs::remove_dir_all(dir);
            }
        }
    }

    #[test]
    fn manual_recursive_update_and_complete_scan_preserve_ports_aggregates() {
        const MIB: usize = 1024 * 1024;

        fn create_sized_file(path: &Path, mebibytes: usize) {
            fs::write(path, vec![0x3c; mebibytes * MIB]).unwrap();
        }

        for deep_ports in [false, true] {
            for compact_manual_result in [false, true] {
                let nonce = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos();
                let dir = std::env::temp_dir().join(format!(
                    "retrotree-manual-ports-aggregate-{}-{nonce}-{deep_ports}-{compact_manual_result}",
                    std::process::id()
                ));
                let root = dir.join("root");
                let cache_path = dir.join("cache");
                let complete_cache_path = dir.join("complete-cache");
                let install = Path::new("ports/RetroTree_TEST_PORT");
                fs::create_dir_all(root.join("ports/RetroTree_TEST_PORT/left")).unwrap();
                fs::create_dir_all(root.join("ports/RetroTree_TEST_PORT/right")).unwrap();
                create_sized_file(&root.join("ports/RetroTree_TEST_PORT/left/four.bin"), 4);
                create_sized_file(&root.join("ports/RetroTree_TEST_PORT/right/eight.bin"), 8);
                let cancel = AtomicBool::new(false);
                let progress = Mutex::new(ScanProgress::default());
                let mut manual =
                    open_with_options(&root, &cache_path, false, deep_ports, &cancel, &progress)
                        .unwrap();
                let id = manual.index.find(install).unwrap();
                assert_eq!(manual.index.nodes()[id as usize].logical, (12 * MIB) as u64);
                create_sized_file(
                    &root.join("ports/RetroTree_TEST_PORT/direct-sixteen.bin"),
                    16,
                );
                manual.update(install, true, &cancel, &progress).unwrap();
                let id = manual.index.find(install).unwrap();
                assert_eq!(manual.index.nodes()[id as usize].logical, (28 * MIB) as u64);
                assert!(manual.index.nodes()[id as usize].complete);
                if compact_manual_result {
                    manual.compact(&cancel).unwrap();
                } else {
                    assert!(manual.automatic_compaction_due());
                }
                drop(manual);

                let complete = open_with_options(
                    &root,
                    &complete_cache_path,
                    false,
                    deep_ports,
                    &cancel,
                    &progress,
                )
                .unwrap();
                let id = complete.index.find(install).unwrap();
                assert_eq!(
                    complete.index.nodes()[id as usize].logical,
                    (28 * MIB) as u64
                );
                assert!(complete.index.nodes()[id as usize].complete);
                assert!(!complete.automatic_compaction_due());
                drop(complete);
                let _ = fs::remove_dir_all(dir);
            }
        }
    }

    #[test]
    fn smart_does_not_descend_to_nested_ports_change_until_parent_is_opened() {
        for compact_after_navigation in [false, true] {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let dir = std::env::temp_dir().join(format!(
                "retrotree-smart-nested-ports-change-{}-{nonce}-{compact_after_navigation}",
                std::process::id()
            ));
            let root = dir.join("root");
            let cache_path = dir.join("cache");
            let install = Path::new("ports/RetroTree_TEST_PORT");
            fs::create_dir_all(root.join("ports")).unwrap();
            let cancel = AtomicBool::new(false);
            let progress = Mutex::new(ScanProgress::default());
            let mut session =
                open_with_options(&root, &cache_path, false, false, &cancel, &progress).unwrap();

            fs::create_dir_all(root.join("ports/RetroTree_TEST_PORT/left")).unwrap();
            fs::create_dir_all(root.join("ports/RetroTree_TEST_PORT/right")).unwrap();
            fs::write(
                root.join("ports/RetroTree_TEST_PORT/left/four.bin"),
                vec![1; 4],
            )
            .unwrap();
            fs::write(
                root.join("ports/RetroTree_TEST_PORT/right/eight.bin"),
                vec![2; 8],
            )
            .unwrap();
            std::thread::sleep(std::time::Duration::from_millis(20));
            session.smart_refresh(&cancel, &progress).unwrap();
            let install_id = session.index.find(install).unwrap();
            assert_eq!(session.index.nodes()[install_id as usize].logical, 12);
            assert!(session.index.nodes()[install_id as usize].complete);
            drop(session);

            let mut session =
                open_with_options(&root, &cache_path, false, false, &cancel, &progress).unwrap();
            let before_smart = session.cache_diagnostics();
            fs::write(
                root.join("ports/RetroTree_TEST_PORT/direct-sixteen.bin"),
                vec![3; 16],
            )
            .unwrap();
            std::thread::sleep(std::time::Duration::from_millis(20));

            // A deep child edit does not change the immediate `ports` listing.
            // Smart therefore performs only the root surface check here.
            let stats = session.smart_refresh(&cancel, &progress).unwrap();
            assert_eq!(stats.directories_checked, 1);
            assert_eq!(stats.directories_changed, 0);
            let install_id = session.index.find(install).unwrap();
            assert_eq!(session.index.nodes()[install_id as usize].logical, 12);
            assert!(session.index.nodes()[install_id as usize].complete);
            let after_smart = session.cache_diagnostics();
            assert_eq!(after_smart.journal_bytes, before_smart.journal_bytes);
            assert_eq!(after_smart.records, before_smart.records);

            // Opening the installation checks its real Ports parent and then
            // scans the detail. This navigation path discovers the direct file.
            let detail = session
                .ports_detail_view(install, true, &cancel, &progress)
                .unwrap();
            assert_eq!(
                detail.nodes()[detail.find(install).unwrap() as usize].logical,
                28
            );
            assert!(detail.find(&install.join("left/four.bin")).is_some());
            assert!(detail.find(&install.join("right/eight.bin")).is_some());
            let install_id = session.index.find(install).unwrap();
            assert_eq!(session.index.nodes()[install_id as usize].logical, 28);
            assert!(session.index.nodes()[install_id as usize].complete);
            assert!(session.automatic_compaction_due());
            if compact_after_navigation {
                session.compact(&cancel).unwrap();
                assert!(!session.automatic_compaction_due());
            }
            drop(session);

            let reopened =
                open_with_options(&root, &cache_path, false, false, &cancel, &progress).unwrap();
            let install_id = reopened.index.find(install).unwrap();
            assert_eq!(reopened.index.nodes()[install_id as usize].logical, 28);
            assert!(reopened.index.nodes()[install_id as usize].complete);
            drop(reopened);
            let _ = fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn automatic_compaction_runs_for_any_pending_journal() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "retrotree-compact-policy-{}-{nonce}",
            std::process::id()
        ));
        let root = dir.join("root");
        let cache_path = dir.join("cache");
        fs::create_dir_all(&root).unwrap();
        let mut session = open(
            &root,
            &cache_path,
            false,
            &AtomicBool::new(false),
            &Mutex::default(),
        )
        .unwrap();
        assert!(!session.automatic_compaction_due());
        assert_eq!(
            session.automatic_compaction_decision(),
            CacheCompactionDecision::NoJournal
        );
        session.records = 1;
        session.journal_bytes = 1;
        session.base_bytes = 8 * 1024 * 1024;
        assert!(session.automatic_compaction_due());
        assert_eq!(
            session.automatic_compaction_decision(),
            CacheCompactionDecision::Ready
        );
        drop(session);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn ports_are_aggregated_by_default_and_details_load_on_demand() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "retrotree-ports-aggregate-{}-{nonce}",
            std::process::id()
        ));
        let root = dir.join("root");
        let cache_path = dir.join("cache");
        fs::create_dir_all(root.join("ports/game/data")).unwrap();
        fs::write(root.join("ports/game/data/rom.bin"), b"1234567").unwrap();
        fs::write(root.join("ports/readme.txt"), b"outside install").unwrap();

        let progress = Mutex::new(ScanProgress::default());
        let cancel = AtomicBool::new(false);
        let mut session = open(&root, &cache_path, false, &cancel, &progress).unwrap();
        assert_eq!(session.index.nodes().len(), session.index.active_len());
        let install_path = Path::new("ports/game");
        let install = session.index.find(install_path).unwrap();
        assert!(
            session.index.nodes()[install as usize]
                .aggregate_generation
                .is_some()
        );
        assert_eq!(
            session.index.nodes()[install as usize].first_child,
            crate::filesystem::index::NONE
        );
        assert_eq!(session.index.nodes()[install as usize].logical, 7);
        assert!(!cache_path.join("ports").exists());

        let detail = session
            .ports_detail_view(install_path, false, &cancel, &progress)
            .unwrap();
        assert!(detail.find(Path::new("ports/game/data/rom.bin")).is_some());
        assert!(
            session
                .index
                .find(Path::new("ports/game/data/rom.bin"))
                .is_none()
        );
        drop(session);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn deep_ports_cache_round_trips_and_smart_detail_refreshes_nested_changes() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "retrotree-ports-deep-{}-{nonce}",
            std::process::id()
        ));
        let root = dir.join("root");
        let cache_path = dir.join("cache");
        fs::create_dir_all(root.join("ports/game/data")).unwrap();
        fs::write(root.join("ports/game/data/old.bin"), b"old").unwrap();
        let progress = Mutex::new(ScanProgress::default());
        let cancel = AtomicBool::new(false);
        let install_path = Path::new("ports/game");
        let mut session =
            open_with_options(&root, &cache_path, false, true, &cancel, &progress).unwrap();
        assert!(
            ports::cache_directory(&cache_path)
                .read_dir()
                .unwrap()
                .any(|entry| entry
                    .unwrap()
                    .path()
                    .extension()
                    .is_some_and(|ext| ext == "rtc"))
        );
        let cached_detail = session
            .ports_detail_view(install_path, false, &cancel, &progress)
            .unwrap();
        assert!(
            cached_detail
                .find(Path::new("ports/game/data/old.bin"))
                .is_some()
        );
        let moved_install = root.join("ports/game-disabled");
        fs::rename(root.join("ports/game"), &moved_install).unwrap();
        assert!(
            session
                .ports_detail_view(install_path, false, &cancel, &progress)
                .unwrap()
                .find(Path::new("ports/game/data/old.bin"))
                .is_some()
        );
        fs::rename(&moved_install, root.join("ports/game")).unwrap();

        // Changing a deep child leaves the installation root stamp unchanged.
        // A Smart detail opening must therefore rescan the subtree instead of
        // treating the secondary cache's root identity as proof of freshness.
        fs::write(root.join("ports/game/data/new.bin"), b"new-content").unwrap();
        let refreshed = session
            .ports_detail_view(install_path, true, &cancel, &progress)
            .unwrap();
        assert!(
            refreshed
                .find(Path::new("ports/game/data/new.bin"))
                .is_some()
        );
        assert_eq!(
            refreshed.nodes()[refreshed.find(install_path).unwrap() as usize].logical,
            14
        );
        assert_eq!(
            session.index.nodes()[session.index.find(install_path).unwrap() as usize].logical,
            14
        );
        drop(session);

        let mut reopened =
            open_with_options(&root, &cache_path, false, true, &cancel, &progress).unwrap();
        let aggregate = reopened.index.find(install_path).unwrap();
        assert_eq!(reopened.index.nodes()[aggregate as usize].logical, 14);
        assert!(
            reopened
                .ports_detail_view(install_path, false, &cancel, &progress)
                .unwrap()
                .find(Path::new("ports/game/data/new.bin"))
                .is_some()
        );
        drop(reopened);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn ports_scan_cache_smart_detail_return_cycle_preserves_sizes_and_tree_identity() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "retrotree-ports-full-cycle-{}-{nonce}",
            std::process::id()
        ));
        let root = dir.join("root");
        let cache_path = dir.join("cache");
        for (install, leaf, size) in [
            ("GTA3", "data/main.rom", 4096usize),
            ("pokemonanil", "game/assets.bin", 4000usize),
        ] {
            let path = root.join("ports").join(install).join(leaf);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, vec![b'x'; size]).unwrap();
        }
        let cancel = AtomicBool::new(false);
        let progress = Mutex::new(ScanProgress::default());
        let initial =
            open_with_options(&root, &cache_path, false, true, &cancel, &progress).unwrap();
        assert!(initial.index.validate_structure());
        let expected = ["ports/GTA3", "ports/pokemonanil"]
            .into_iter()
            .map(|path| {
                let id = initial.index.find(Path::new(path)).unwrap();
                let node = &initial.index.nodes()[id as usize];
                (
                    PathBuf::from(path),
                    node.logical,
                    node.allocated,
                    node.complete,
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(expected[0].1, 4096);
        assert_eq!(expected[1].1, 4000);
        let ports_id = initial.index.find(Path::new("ports")).unwrap();
        let initial_ports_size = initial.index.nodes()[ports_id as usize].logical;
        drop(initial);

        let mut reopened =
            open_with_options(&root, &cache_path, false, true, &cancel, &progress).unwrap();
        assert_eq!(reopened.origin, Origin::Cache);
        assert!(reopened.index.validate_structure());
        assert_eq!(
            reopened.index.nodes()[reopened.index.find(Path::new("ports")).unwrap() as usize]
                .logical,
            initial_ports_size
        );
        for (path, logical, allocated, complete) in &expected {
            let id = reopened.index.find(path).unwrap();
            let node = &reopened.index.nodes()[id as usize];
            assert_eq!(
                (node.logical, node.allocated, node.complete),
                (*logical, *allocated, *complete)
            );
        }

        reopened.smart_refresh(&cancel, &progress).unwrap();
        assert!(reopened.index.validate_structure());
        let mut browser = crate::browser::Browser::default();
        let ports_id = reopened.index.find(Path::new("ports")).unwrap();
        assert!(browser.enter(&reopened.index, crate::treemap::Target::Node(ports_id)));
        let install_id = reopened.index.find(Path::new("ports/GTA3")).unwrap();
        browser.focus = Some(crate::treemap::Target::Node(install_id));
        let install_checkpoint = browser.checkpoint(&reopened.index, None);
        let gta3_detail = reopened
            .ports_detail_view(Path::new("ports/GTA3"), true, &cancel, &progress)
            .unwrap();
        browser.restore(&reopened.index, install_checkpoint);
        let install_id = gta3_detail.find(Path::new("ports/GTA3")).unwrap();
        assert!(browser.enter(&gta3_detail, crate::treemap::Target::Node(install_id)));
        assert_eq!(browser.location.path, Path::new("ports/GTA3"));
        let detail_file = gta3_detail
            .find(Path::new("ports/GTA3/data/main.rom"))
            .unwrap();
        assert!(gta3_detail.relative_path(detail_file).is_some());
        assert!(browser.back());
        let return_checkpoint = browser.checkpoint(&gta3_detail, None);
        browser.restore(&reopened.index, return_checkpoint);
        assert_eq!(browser.location.path, Path::new("ports"));
        assert!(browser.back());
        assert!(browser.location.path.as_os_str().is_empty());

        for (path, logical, allocated, complete) in &expected {
            let id = reopened.index.find(path).unwrap();
            let node = &reopened.index.nodes()[id as usize];
            assert_eq!(
                (node.logical, node.allocated, node.complete),
                (*logical, *allocated, *complete)
            );
            let detail = reopened
                .ports_detail_view(path, true, &cancel, &progress)
                .unwrap();
            assert!(detail.validate_structure());
            assert!(
                detail
                    .find(&path.join(if path.ends_with("GTA3") {
                        "data/main.rom"
                    } else {
                        "game/assets.bin"
                    }))
                    .is_some()
            );
            let detail_root = detail.find(path).unwrap();
            assert_eq!(detail.nodes()[detail_root as usize].logical, *logical);
            let global_id = reopened.index.find(path).unwrap();
            assert_eq!(reopened.index.nodes()[global_id as usize].logical, *logical);
        }
        let before_return = reopened.index.nodes()
            [reopened.index.find(Path::new("ports")).unwrap() as usize]
            .logical;
        drop(reopened);

        let final_open =
            open_with_options(&root, &cache_path, false, true, &cancel, &progress).unwrap();
        assert!(final_open.index.validate_structure());
        assert_eq!(
            final_open.index.nodes()[final_open.index.find(Path::new("ports")).unwrap() as usize]
                .logical,
            before_return
        );
        for (path, logical, allocated, complete) in expected {
            let id = final_open.index.find(&path).unwrap();
            let node = &final_open.index.nodes()[id as usize];
            assert_eq!(
                (node.logical, node.allocated, node.complete),
                (logical, allocated, complete)
            );
            assert!(final_open.index.relative_path(id).as_deref() == Some(path.as_path()));
        }
        drop(final_open);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn corrupt_secondary_ports_segment_falls_back_to_a_fresh_detail_scan() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "retrotree-ports-corrupt-segment-{}-{nonce}",
            std::process::id()
        ));
        let root = dir.join("root");
        let cache_path = dir.join("cache");
        fs::create_dir_all(root.join("ports/game/data")).unwrap();
        fs::write(root.join("ports/game/data/rom.bin"), b"valid data").unwrap();
        let progress = Mutex::new(ScanProgress::default());
        let cancel = AtomicBool::new(false);
        let install_path = Path::new("ports/game");
        let session =
            open_with_options(&root, &cache_path, false, true, &cancel, &progress).unwrap();
        drop(session);

        let segment = ports::cache_directory(&cache_path)
            .read_dir()
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| path.extension().is_some_and(|extension| extension == "rtc"))
            .expect("initial deep scan should create a segment");
        let mut corrupt = fs::read(&segment).unwrap();
        assert!(corrupt.len() > 20);
        corrupt[20] ^= 0x80;
        fs::write(segment, corrupt).unwrap();

        let mut reopened =
            open_with_options(&root, &cache_path, false, true, &cancel, &progress).unwrap();
        let detail = reopened
            .ports_detail_view(install_path, false, &cancel, &progress)
            .expect("a corrupt secondary segment should be rebuilt from Ports");
        assert!(detail.find(Path::new("ports/game/data/rom.bin")).is_some());
        let aggregate = reopened.index.find(install_path).unwrap();
        assert_eq!(reopened.index.nodes()[aggregate as usize].logical, 10);
        assert!(reopened.index.nodes()[aggregate as usize].complete);

        drop(reopened);
        let mut recovered =
            open_with_options(&root, &cache_path, false, true, &cancel, &progress).unwrap();
        let cached_again = recovered
            .ports_detail_view(install_path, false, &cancel, &progress)
            .unwrap();
        assert!(
            cached_again
                .find(Path::new("ports/game/data/rom.bin"))
                .is_some()
        );
        drop(recovered);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn exploring_ports_keeps_root_and_sibling_aggregates_stable_after_reopen() {
        for deep_ports in [false, true] {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let dir = std::env::temp_dir().join(format!(
                "retrotree-ports-aggregate-stability-{}-{nonce}-{deep_ports}",
                std::process::id()
            ));
            let root = dir.join("root");
            let cache_path = dir.join("cache");
            fs::create_dir_all(root.join("ports/game/data")).unwrap();
            fs::create_dir_all(root.join("ports/other")).unwrap();
            fs::create_dir_all(root.join("ordinary/nested")).unwrap();
            fs::write(root.join("ports/game/data/game.bin"), [1; 11]).unwrap();
            fs::write(root.join("ports/other/other.bin"), [2; 13]).unwrap();
            fs::write(root.join("ordinary/nested/ordinary.bin"), [3; 7]).unwrap();
            let progress = Mutex::new(ScanProgress::default());
            let cancel = AtomicBool::new(false);
            let game_path = Path::new("ports/game");
            let ordinary_path = Path::new("ordinary");
            let mut session =
                open_with_options(&root, &cache_path, false, deep_ports, &cancel, &progress)
                    .unwrap();
            let size = |index: &Index, path: &Path| {
                let id = index.find(path).unwrap();
                index.nodes()[id as usize].logical
            };
            assert_eq!(size(&session.index, Path::new("")), 31);
            assert_eq!(size(&session.index, Path::new("ports")), 24);
            assert_eq!(size(&session.index, game_path), 11);
            assert_eq!(size(&session.index, ordinary_path), 7);
            let detail = session
                .ports_detail_view(game_path, false, &cancel, &progress)
                .unwrap();
            assert!(detail.find(Path::new("ports/game/data/game.bin")).is_some());
            assert_eq!(size(&detail, Path::new("")), 31);
            assert_eq!(size(&detail, Path::new("ports")), 24);
            assert_eq!(size(&detail, game_path), 11);
            assert_eq!(size(&detail, ordinary_path), 7);
            assert_eq!(size(&session.index, Path::new("")), 31);
            assert_eq!(size(&session.index, ordinary_path), 7);
            drop(session);

            let reopened =
                open_with_options(&root, &cache_path, false, deep_ports, &cancel, &progress)
                    .unwrap();
            assert_eq!(size(&reopened.index, Path::new("")), 31);
            assert_eq!(size(&reopened.index, Path::new("ports")), 24);
            assert_eq!(size(&reopened.index, game_path), 11);
            assert_eq!(size(&reopened.index, ordinary_path), 7);
            drop(reopened);
            let _ = fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn prolonged_session_persists_many_small_updates_without_losing_index_state() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "retrotree-cache-long-session-{}-{nonce}",
            std::process::id()
        ));
        let root = dir.join("root");
        let cache_path = dir.join("cache");
        fs::create_dir_all(root.join("branch")).unwrap();
        let progress = Mutex::new(ScanProgress::default());
        let cancel = AtomicBool::new(false);
        let mut session = open(&root, &cache_path, false, &cancel, &progress).unwrap();
        for n in 0..128 {
            fs::write(
                root.join("branch").join(format!("entry-{n:04}.rom")),
                [n as u8],
            )
            .unwrap();
            session
                .update(Path::new("branch"), false, &cancel, &progress)
                .unwrap();
        }
        assert_eq!(session.cache_diagnostics().records, 128);
        assert!(session.automatic_compaction_due());
        let branch = session.index.find(Path::new("branch")).unwrap();
        let expected_entries = session.index.subtree_entries(branch);
        assert_eq!(expected_entries, 129);
        session.compact(&cancel).unwrap();
        drop(session);
        let reopened = open(&root, &cache_path, false, &cancel, &progress).unwrap();
        let branch = reopened.index.find(Path::new("branch")).unwrap();
        assert_eq!(reopened.index.subtree_entries(branch), expected_entries);
        assert_eq!(reopened.cache_diagnostics().records, 0);
        drop(reopened);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn rtcache3_is_regenerated_without_touching_the_scanned_fixture() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "retrotree-legacy-cache-{}-{nonce}",
            std::process::id()
        ));
        let root = dir.join("root");
        let cache_dir = dir.join("cache");
        fs::create_dir_all(root.join("ports/game")).unwrap();
        fs::write(root.join("ports/game/keep.rom"), b"untouched").unwrap();
        fs::create_dir_all(&cache_dir).unwrap();
        let scope = identity::identify(&root).unwrap();
        let mut key = Vec::new();
        codec::put_scope(&mut key, &scope).unwrap();
        let cache_file = cache_dir.join(format!("rt-{:016x}.rtc", codec::checksum(&key)));
        fs::write(&cache_file, b"RTCACHE3legacy fixture").unwrap();

        let progress = Mutex::new(ScanProgress::default());
        let session = open(&root, &cache_dir, false, &AtomicBool::new(false), &progress).unwrap();
        assert!(session.regenerated_legacy_cache);
        assert_eq!(&fs::read(&cache_file).unwrap()[..8], b"RTCACHE4");
        assert_eq!(
            fs::read(root.join("ports/game/keep.rom")).unwrap(),
            b"untouched"
        );
        drop(session);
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
    fn smart_refresh_write_totals_include_each_later_journal_write() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "retrotree-smart-write-total-{}-{nonce}",
            std::process::id()
        ));
        let root = dir.join("root");
        let cache_path = dir.join("cache");
        fs::create_dir_all(&root).unwrap();
        let cancel = AtomicBool::new(false);
        let progress = Mutex::new(ScanProgress::default());
        let mut session = open(&root, &cache_path, false, &cancel, &progress).unwrap();

        fs::create_dir_all(root.join("first")).unwrap();
        fs::write(root.join("first/one.rom"), b"one").unwrap();
        let first = session.smart_refresh(&cancel, &progress).unwrap();
        assert!(first.written_bytes > 0);

        fs::create_dir_all(root.join("second")).unwrap();
        fs::write(root.join("second/two.rom"), b"two").unwrap();
        let second = session.smart_refresh(&cancel, &progress).unwrap();
        assert!(second.written_bytes > 0);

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
            let path = session.index.relative_path(id as u32).unwrap();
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
