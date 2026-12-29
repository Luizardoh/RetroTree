use retrotree::filesystem::cache::{self, Session, SmartCheckReason};
use retrotree::filesystem::scanner::ScanProgress;
use retrotree::storage::{self, DeleteTarget};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::thread::{self, JoinHandle};

fn delete_reconciliation_paths(targets: &[PathBuf]) -> Vec<PathBuf> {
    let mut parents = HashSet::new();
    for target in targets {
        let parent = target
            .parent()
            .unwrap_or_else(|| std::path::Path::new(""))
            .to_owned();
        parents.insert(parent.clone());
        if let Some(grandparent) = parent.parent() {
            parents.insert(grandparent.to_owned());
        }
    }
    let mut paths: Vec<_> = parents.into_iter().collect();
    paths.sort_by(|a, b| {
        a.components()
            .count()
            .cmp(&b.components().count())
            .then_with(|| a.cmp(b))
    });
    paths
}

fn reload_after_reconciliation_error(
    session: &mut Option<Session>,
    root: &std::path::Path,
    cache_dir: &std::path::Path,
    deep_ports: bool,
    stale_path: &std::path::Path,
    progress: &Mutex<ScanProgress>,
) -> Result<(), String> {
    *session = Some(
        cache::open_with_options(
            root,
            cache_dir,
            false,
            deep_ports,
            &AtomicBool::new(false),
            progress,
        )
        .map_err(|error| format!("No se pudo recargar la caché: {error}"))?,
    );
    session
        .as_mut()
        .expect("session was just reloaded")
        .mark_stale(stale_path)
        .map_err(|error| {
            format!(
                "La rama {} puede seguir desactualizada: {error}",
                stale_path.display()
            )
        })
}

pub enum Job {
    Open(PathBuf, bool, bool),
    Update(PathBuf, bool),
    SmartRefresh,
    Delete(Vec<DeleteTarget>),
    Compact,
    AutoCompact(CompactionTrigger),
    LoadPortsDetails(PathBuf, bool),
    ConfigureDeepPorts(bool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompactionTrigger {
    PendingJournal,
    NormalExit,
}

impl CompactionTrigger {
    fn label(self) -> &'static str {
        match self {
            Self::PendingJournal => "journal persistente pendiente",
            Self::NormalExit => "salida normal",
        }
    }
}
pub struct ResultData {
    pub session: Option<Session>,
    pub error: Option<String>,
    pub roots: Vec<PathBuf>,
    pub capacity: Option<(u64, u64)>,
    pub cancelled: bool,
    pub operation_errors: Vec<String>,
    pub operation_cancelled: bool,
    pub smart_stats: Option<retrotree::filesystem::cache::SmartRefreshStats>,
    pub view_index: Option<Arc<retrotree::filesystem::index::Index>>,
}
pub struct IndexSnapshot {
    pub index: Arc<retrotree::filesystem::index::Index>,
    pub path: PathBuf,
    pub revision: u64,
}
pub struct Worker {
    cancel: Arc<AtomicBool>,
    pub progress: Arc<Mutex<ScanProgress>>,
    rx: mpsc::Receiver<ResultData>,
    snapshot_rx: mpsc::Receiver<IndexSnapshot>,
    join: Option<JoinHandle<()>>,
}
pub fn cache_dir(config: Option<PathBuf>) -> PathBuf {
    config.unwrap_or_else(|| {
        let base = std::env::var_os(if cfg!(windows) {
            "LOCALAPPDATA"
        } else {
            "XDG_CACHE_HOME"
        })
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".cache")));
        base.map(|p| p.join("RetroTree").join("cache"))
            .unwrap_or_default()
    })
}
impl Worker {
    pub fn start(job: Job, session: Option<Session>, dir: PathBuf, roots: Vec<PathBuf>) -> Self {
        Self::start_inner(job, session, dir, roots, std::time::Duration::ZERO)
    }

    #[cfg(test)]
    pub fn start_delayed_smart(
        session: Session,
        dir: PathBuf,
        roots: Vec<PathBuf>,
        delay: std::time::Duration,
    ) -> Self {
        Self::start_inner(Job::SmartRefresh, Some(session), dir, roots, delay)
    }

    fn start_inner(
        job: Job,
        mut session: Option<Session>,
        dir: PathBuf,
        mut roots: Vec<PathBuf>,
        start_delay: std::time::Duration,
    ) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Mutex::new(ScanProgress::default()));
        let c = Arc::clone(&cancel);
        let p = Arc::clone(&progress);
        let (tx, rx) = mpsc::channel();
        let (snapshot_tx, snapshot_rx) = mpsc::sync_channel(1);
        let join = thread::spawn(move || {
            let worker_started = std::time::Instant::now();
            let job_name = match &job {
                Job::Open(_, rebuild, _) => {
                    if *rebuild {
                        "open_rebuild"
                    } else {
                        "open"
                    }
                }
                Job::Update(_, recursive) => {
                    if *recursive {
                        "update_recursive"
                    } else {
                        "update_surface"
                    }
                }
                Job::SmartRefresh => "smart_refresh",
                Job::Delete(_) => "delete",
                Job::Compact => "compact",
                Job::AutoCompact(_) => "auto_compact",
                Job::LoadPortsDetails(_, _) => "load_ports_details",
                Job::ConfigureDeepPorts(true) => "enable_deep_ports",
                Job::ConfigureDeepPorts(false) => "disable_deep_ports",
            };
            retrotree::startup_trace::event("worker_job_started", format_args!("job={job_name}"));
            if !start_delay.is_zero() {
                thread::sleep(start_delay);
            }
            let old_root = session
                .as_ref()
                .filter(|s| s.is_persistent())
                .map(|s| s.scope.logical_root.clone());
            let deep_ports = session.as_ref().is_some_and(|s| s.deep_ports);
            let mut operation_errors = Vec::new();
            let mut operation_cancelled = false;
            let mut smart_stats = None;
            let mut view_index = None;
            let result = (|| -> std::io::Result<()> {
                match job {
                    Job::Open(root, rebuild, deep_ports) => {
                        drop(session.take());
                        let stage_started = std::time::Instant::now();
                        roots = retrotree::storage::available_roots(&root);
                        retrotree::startup_trace::event(
                            "root_discovery_complete",
                            format_args!(
                                "duration_us={} roots={}",
                                stage_started.elapsed().as_micros(),
                                roots.len()
                            ),
                        );
                        if dir.as_os_str().is_empty() {
                            return Err(std::io::Error::other("caché sin configurar"));
                        }
                        let stage_started = std::time::Instant::now();
                        session = Some(cache::open_with_options(
                            &root, &dir, rebuild, deep_ports, &c, &p,
                        )?);
                        let loaded = session.as_ref().expect("cache open just succeeded");
                        retrotree::startup_trace::event(
                            "cache_open_complete",
                            format_args!(
                                "duration_us={} origin={:?} nodes={} bytes={} load_ms={}",
                                stage_started.elapsed().as_micros(),
                                loaded.origin,
                                loaded.index.nodes().len(),
                                loaded.disk_bytes,
                                loaded.load_ms
                            ),
                        );
                    }
                    Job::Update(path, recursive) => {
                        session
                            .as_mut()
                            .ok_or_else(|| std::io::Error::other("sin índice"))?
                            .update(&path, recursive, &c, &p)?;
                    }
                    Job::SmartRefresh => {
                        retrotree::startup_trace::event("smart_worker_started", "");
                        cache::smart_trace_event("worker_started", "job=smart_refresh");
                        let mut last_publish = std::time::Instant::now();
                        let mut snapshot_revision = 0u64;
                        let mut publish =
                            |index: Arc<retrotree::filesystem::index::Index>,
                             path: PathBuf,
                             reason: SmartCheckReason| {
                                if last_publish.elapsed() < std::time::Duration::from_millis(100) {
                                    cache::smart_trace_event(
                                        "snapshot_throttled",
                                        format_args!(
                                            "path={} reason={}",
                                            path.display(),
                                            reason.label()
                                        ),
                                    );
                                    return;
                                }
                                last_publish = std::time::Instant::now();
                                let revision = snapshot_revision.saturating_add(1);
                                if snapshot_tx
                                    .try_send(IndexSnapshot {
                                        index: Arc::clone(&index),
                                        path: path.clone(),
                                        revision,
                                    })
                                    .is_ok()
                                {
                                    snapshot_revision = revision;
                                    cache::smart_trace_snapshot(
                                        "snapshot_published",
                                        &path,
                                        &index,
                                    );
                                    cache::smart_trace_event(
                                        "snapshot_published_identity",
                                        format_args!(
                                            "revision={revision} index_identity={:p} nodes={}",
                                            Arc::as_ptr(&index),
                                            index.nodes().len()
                                        ),
                                    );
                                }
                            };
                        smart_stats = Some(
                            session
                                .as_mut()
                                .ok_or_else(|| std::io::Error::other("sin índice"))?
                                .smart_refresh_with_snapshot(&c, &p, &mut publish)?,
                        );
                        retrotree::startup_trace::event(
                            "smart_worker_finished",
                            format_args!("stats={:?}", smart_stats),
                        );
                    }
                    Job::Delete(targets) => {
                        let active = session
                            .as_mut()
                            .ok_or_else(|| std::io::Error::other("sin índice"))?;
                        if !storage::supports_safe_deletion() {
                            return Err(std::io::Error::new(
                                std::io::ErrorKind::Unsupported,
                                "eliminación segura deshabilitada en esta plataforma",
                            ));
                        }
                        let adapter = storage::open_root(&active.scope.logical_root)?;
                        let mut attempted_targets = Vec::new();
                        let mut directories = Vec::new();
                        for target in targets {
                            if c.load(Ordering::Acquire) {
                                operation_cancelled = true;
                                break;
                            }
                            attempted_targets.push(target.path.clone());
                            if target.kind == retrotree::storage::EntryKind::Directory {
                                directories.push(target.path.clone());
                            }
                            let label = target.path.display().to_string();
                            match adapter.delete(&target, &c, &mut |delta| {
                                let mut state = p.lock().unwrap_or_else(|e| e.into_inner());
                                state.files = state.files.saturating_add(delta.files);
                                state.directories =
                                    state.directories.saturating_add(delta.directories);
                                state.entries = state
                                    .entries
                                    .saturating_add(delta.files)
                                    .saturating_add(delta.directories);
                                state.current_directory = target.path.clone();
                            }) {
                                Ok(_) => {}
                                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {
                                    operation_cancelled = true;
                                    break;
                                }
                                Err(error) => operation_errors.push(format!("{label}: {error}")),
                            }
                        }
                        let parents = delete_reconciliation_paths(&attempted_targets);
                        for parent in parents {
                            let update_cancel = AtomicBool::new(false);
                            let update = session
                                .as_mut()
                                .ok_or_else(|| std::io::Error::other("sin índice"))?
                                .update(&parent, false, &update_cancel, &p);
                            if let Err(error) = update {
                                operation_errors.push(format!(
                                    "No se pudo reconciliar {}: {error}",
                                    parent.display()
                                ));
                                let root = session.as_ref().map(|s| s.scope.logical_root.clone());
                                drop(session.take());
                                if let Some(root) = root
                                    && let Err(recovery_error) = reload_after_reconciliation_error(
                                        &mut session,
                                        &root,
                                        &dir,
                                        deep_ports,
                                        &parent,
                                        &p,
                                    )
                                {
                                    operation_errors.push(recovery_error);
                                }
                            }
                        }
                        directories.sort();
                        directories.dedup();
                        for directory in directories {
                            if adapter.open_directory(&directory).is_err() {
                                continue;
                            }
                            let update_cancel = AtomicBool::new(false);
                            if let Err(error) = session
                                .as_mut()
                                .ok_or_else(|| std::io::Error::other("sin índice"))?
                                .update(&directory, true, &update_cancel, &p)
                            {
                                operation_errors.push(format!(
                                    "No se pudo reconciliar {}: {error}",
                                    directory.display()
                                ));
                                let root = session.as_ref().map(|s| s.scope.logical_root.clone());
                                drop(session.take());
                                if let Some(root) = root
                                    && let Err(recovery_error) = reload_after_reconciliation_error(
                                        &mut session,
                                        &root,
                                        &dir,
                                        deep_ports,
                                        &directory,
                                        &p,
                                    )
                                {
                                    operation_errors.push(recovery_error);
                                }
                            }
                        }
                    }
                    Job::Compact => {
                        let active = session
                            .as_mut()
                            .ok_or_else(|| std::io::Error::other("sin índice"))?;
                        let diagnostics = active.cache_diagnostics();
                        let started = std::time::Instant::now();
                        let previous_bytes = active.disk_bytes;
                        cache::smart_trace_event(
                            "cache_compaction_started",
                            format_args!(
                                "trigger=manual base_bytes={} journal_bytes={} records={}",
                                diagnostics.base_bytes,
                                diagnostics.journal_bytes,
                                diagnostics.records
                            ),
                        );
                        if let Err(error) = active.compact(&c) {
                            cache::smart_trace_event(
                                "cache_compaction_finished",
                                format_args!(
                                    "trigger=manual result=failed duration_ms={} previous_bytes={} error={error}",
                                    started.elapsed().as_millis(),
                                    previous_bytes
                                ),
                            );
                            return Err(error);
                        }
                        let diagnostics = active.cache_diagnostics();
                        cache::smart_trace_event(
                            "cache_compaction_finished",
                            format_args!(
                                "trigger=manual result=complete duration_ms={} previous_bytes={} current_bytes={} base_bytes={} journal_bytes={} records={}",
                                started.elapsed().as_millis(),
                                previous_bytes,
                                active.disk_bytes,
                                diagnostics.base_bytes,
                                diagnostics.journal_bytes,
                                diagnostics.records
                            ),
                        );
                    }
                    Job::AutoCompact(trigger) => {
                        let active = session
                            .as_mut()
                            .ok_or_else(|| std::io::Error::other("sin índice"))?;
                        let diagnostics = active.cache_diagnostics();
                        let started = std::time::Instant::now();
                        let previous_bytes = active.disk_bytes;
                        let previous_nodes = active.index.subtree_entries(0);
                        let previous_records = diagnostics.records;
                        retrotree::startup_trace::event(
                            "automatic_cache_compaction_started",
                            format_args!(
                                "trigger={} decision={} base_bytes={} journal_bytes={} records={} replay_ms={} nodes={}",
                                trigger.label(),
                                active.automatic_compaction_decision().label(),
                                diagnostics.base_bytes,
                                diagnostics.journal_bytes,
                                diagnostics.records,
                                diagnostics.replay_ms,
                                previous_nodes
                            ),
                        );
                        cache::smart_trace_event(
                            "cache_compaction_started",
                            format_args!(
                                "trigger=automatic:{} base_bytes={} journal_bytes={} records={}",
                                trigger.label(),
                                diagnostics.base_bytes,
                                diagnostics.journal_bytes,
                                diagnostics.records
                            ),
                        );
                        if let Err(error) = active.compact(&c) {
                            retrotree::startup_trace::event(
                                "automatic_cache_compaction_finished",
                                format_args!(
                                    "result=failed duration_ms={} previous_bytes={} nodes={} consolidated_records={} reason={error}",
                                    started.elapsed().as_millis(),
                                    previous_bytes,
                                    previous_nodes,
                                    previous_records
                                ),
                            );
                            cache::smart_trace_event(
                                "cache_compaction_finished",
                                format_args!(
                                    "trigger=automatic:{} result=failed duration_ms={} previous_bytes={} consolidated_records={} error={error}",
                                    trigger.label(),
                                    started.elapsed().as_millis(),
                                    previous_bytes,
                                    previous_records
                                ),
                            );
                            return Err(error);
                        }
                        let diagnostics = active.cache_diagnostics();
                        retrotree::startup_trace::event(
                            "automatic_cache_compaction_finished",
                            format_args!(
                                "result=complete duration_ms={} previous_bytes={} current_bytes={} nodes={} consolidated_records={} last_compaction={:?}",
                                started.elapsed().as_millis(),
                                previous_bytes,
                                active.disk_bytes,
                                active.index.subtree_entries(0),
                                previous_records,
                                diagnostics.last_compaction
                            ),
                        );
                        cache::smart_trace_event(
                            "cache_compaction_finished",
                            format_args!(
                                "trigger=automatic:{} result=complete duration_ms={} previous_bytes={} current_bytes={} consolidated_records={} base_bytes={} journal_bytes={} records={}",
                                trigger.label(),
                                started.elapsed().as_millis(),
                                previous_bytes,
                                active.disk_bytes,
                                previous_records,
                                diagnostics.base_bytes,
                                diagnostics.journal_bytes,
                                diagnostics.records
                            ),
                        );
                        retrotree::startup_trace::event(
                            "cache_compaction_final_stats",
                            format_args!(
                                "base_bytes={} journal_bytes={} records={}",
                                diagnostics.base_bytes,
                                diagnostics.journal_bytes,
                                diagnostics.records
                            ),
                        );
                    }
                    Job::LoadPortsDetails(path, verify_surface) => {
                        let active = session
                            .as_mut()
                            .ok_or_else(|| std::io::Error::other("sin índice"))?;
                        view_index =
                            Some(active.ports_detail_view(&path, verify_surface, &c, &p)?);
                    }
                    Job::ConfigureDeepPorts(enabled) => {
                        session
                            .as_mut()
                            .ok_or_else(|| std::io::Error::other("sin índice"))?
                            .configure_deep_ports(enabled, &c, &p)?;
                    }
                }
                Ok(())
            })();
            if job_name == "smart_refresh" {
                match &result {
                    Ok(()) => cache::smart_trace_event(
                        "worker_finished",
                        "job=smart_refresh result=complete",
                    ),
                    Err(error) => cache::smart_trace_event(
                        "worker_finished",
                        format_args!("job=smart_refresh result=failed error={error}"),
                    ),
                }
            }
            let error = result.err().map(|e| e.to_string());
            if error.is_some() && session.is_some() {
                // An update can fail after changing RAM. Reload the last valid persisted state.
                drop(session.take());
                if let Some(root) = old_root {
                    session = cache::open_with_options(
                        &root,
                        &dir,
                        false,
                        deep_ports,
                        &AtomicBool::new(false),
                        &p,
                    )
                    .ok();
                }
            }
            let capacity_started = std::time::Instant::now();
            let capacity = session
                .as_ref()
                .and_then(|s| retrotree::storage::volume_capacity(&s.scope.real_root));
            if matches!(job_name, "open" | "open_rebuild") {
                retrotree::startup_trace::event(
                    "volume_capacity_complete",
                    format_args!(
                        "duration_us={} available={}",
                        capacity_started.elapsed().as_micros(),
                        capacity.is_some()
                    ),
                );
            }
            let cancelled = c.load(Ordering::Acquire) && error.is_some();
            retrotree::startup_trace::event(
                "worker_result_ready",
                format_args!(
                    "job={job_name} duration_us={} error={:?}",
                    worker_started.elapsed().as_micros(),
                    error
                ),
            );
            let _ = tx.send(ResultData {
                cancelled,
                session,
                error,
                roots,
                capacity,
                operation_errors,
                operation_cancelled,
                smart_stats,
                view_index,
            });
        });
        Self {
            cancel,
            progress,
            rx,
            snapshot_rx,
            join: Some(join),
        }
    }
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
    }
    pub fn poll(&mut self) -> Option<ResultData> {
        match self.rx.try_recv() {
            Ok(v) => {
                if let Some(j) = self.join.take() {
                    let _ = j.join();
                }
                Some(v)
            }
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(ResultData {
                session: None,
                error: Some("trabajador detenido".into()),
                roots: Vec::new(),
                capacity: None,
                cancelled: false,
                operation_errors: Vec::new(),
                operation_cancelled: false,
                smart_stats: None,
                view_index: None,
            }),
        }
    }
    pub fn poll_snapshot(&mut self) -> Option<IndexSnapshot> {
        let mut latest = None;
        while let Ok(snapshot) = self.snapshot_rx.try_recv() {
            latest = Some(snapshot);
        }
        latest
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel();
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::AtomicBool;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temporary_directory(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "retrotree-worker-{label}-{}-{nonce}",
            std::process::id()
        ))
    }

    #[test]
    fn delete_reconciliation_includes_parent_edges_in_shallow_first_order() {
        let targets = vec![
            PathBuf::from("library/a/file.rom"),
            PathBuf::from("library/b"),
        ];

        assert_eq!(
            delete_reconciliation_paths(&targets),
            vec![
                PathBuf::new(),
                PathBuf::from("library"),
                PathBuf::from("library/a")
            ]
        );
    }

    #[test]
    fn deletion_reconciliation_refreshes_parent_entry_metadata_before_child_listing() {
        let base = temporary_directory("delete-reconcile");
        let root = base.join("root");
        let cache_dir = base.join("cache");
        let child = root.join("library").join("dir");
        fs::create_dir_all(&child).unwrap();
        let file = child.join("item.rom");
        fs::write(&file, b"fixture").unwrap();

        let mut session = cache::open(
            &root,
            &cache_dir,
            false,
            &AtomicBool::new(false),
            &Mutex::default(),
        )
        .unwrap();
        let child_path = PathBuf::from("library/dir");
        let child_id = session.index.find(&child_path).unwrap();
        let old_stamp = session.index.nodes()[child_id as usize].modified_ns;

        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::remove_file(file).unwrap();
        let target = PathBuf::from("library/dir/item.rom");
        let progress = Mutex::default();
        for path in delete_reconciliation_paths(&[target]) {
            session
                .update(&path, false, &AtomicBool::new(false), &progress)
                .unwrap();
        }

        let child_id = session.index.find(&child_path).unwrap();
        let cached_stamp = session.index.nodes()[child_id as usize].modified_ns;
        let adapter = storage::open_root(&root).unwrap();
        let mut listing = adapter
            .open_directory(std::path::Path::new("library"))
            .unwrap();
        let actual_stamp = listing
            .next_entry()
            .unwrap()
            .expect("fixture child directory remains")
            .modified_ns;
        assert_ne!(
            old_stamp, actual_stamp,
            "fixture must change directory metadata"
        );
        assert_eq!(cached_stamp, actual_stamp);
        assert!(session.index.nodes()[child_id as usize].complete);
    }
}
