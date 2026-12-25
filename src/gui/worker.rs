use retrotree::filesystem::cache::{self, Session};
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

pub enum Job {
    Open(PathBuf, bool),
    Update(PathBuf, bool),
    SmartRefresh,
    Delete(Vec<DeleteTarget>),
    Compact,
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
}
pub struct IndexSnapshot {
    pub index: Arc<retrotree::filesystem::index::Index>,
    pub path: PathBuf,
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
            if !start_delay.is_zero() {
                thread::sleep(start_delay);
            }
            let old_root = session
                .as_ref()
                .filter(|s| s.is_persistent())
                .map(|s| s.scope.logical_root.clone());
            let mut operation_errors = Vec::new();
            let mut operation_cancelled = false;
            let mut smart_stats = None;
            let result = (|| -> std::io::Result<()> {
                match job {
                    Job::Open(root, rebuild) => {
                        drop(session.take());
                        roots = retrotree::storage::available_roots(&root);
                        if dir.as_os_str().is_empty() {
                            return Err(std::io::Error::other("caché sin configurar"));
                        }
                        session = Some(cache::open(&root, &dir, rebuild, &c, &p)?);
                    }
                    Job::Update(path, recursive) => {
                        session
                            .as_mut()
                            .ok_or_else(|| std::io::Error::other("sin índice"))?
                            .update(&path, recursive, &c, &p)?;
                    }
                    Job::SmartRefresh => {
                        let mut last_publish = std::time::Instant::now();
                        let mut publish = |index, path, _reason| {
                            if last_publish.elapsed() < std::time::Duration::from_millis(100) {
                                return;
                            }
                            last_publish = std::time::Instant::now();
                            let _ = snapshot_tx.try_send(IndexSnapshot { index, path });
                        };
                        smart_stats = Some(
                            session
                                .as_mut()
                                .ok_or_else(|| std::io::Error::other("sin índice"))?
                                .smart_refresh_with_snapshot(&c, &p, &mut publish)?,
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
                        let mut parents = Vec::new();
                        let mut directories = Vec::new();
                        for target in targets {
                            if c.load(Ordering::Acquire) {
                                operation_cancelled = true;
                                break;
                            }
                            parents.push(
                                target
                                    .path
                                    .parent()
                                    .unwrap_or_else(|| std::path::Path::new(""))
                                    .to_owned(),
                            );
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
                                if let Some(active) = session.as_mut()
                                    && let Err(stale_error) = active.mark_stale(&directory)
                                {
                                    operation_errors.push(format!(
                                        "La rama {} puede seguir desactualizada: {stale_error}",
                                        directory.display()
                                    ));
                                }
                            }
                        }
                        let mut seen = HashSet::new();
                        parents.retain(|path| seen.insert(path.clone()));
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
                                if let Some(root) = root {
                                    session = cache::open(
                                        &root,
                                        &dir,
                                        false,
                                        &AtomicBool::new(false),
                                        &p,
                                    )
                                    .ok();
                                }
                                if let Some(active) = session.as_mut()
                                    && let Err(stale_error) = active.mark_stale(&parent)
                                {
                                    operation_errors.push(format!(
                                        "La rama {} puede seguir desactualizada: {stale_error}",
                                        parent.display()
                                    ));
                                }
                            }
                        }
                    }
                    Job::Compact => session
                        .as_mut()
                        .ok_or_else(|| std::io::Error::other("sin índice"))?
                        .compact(&c)?,
                }
                Ok(())
            })();
            let error = result.err().map(|e| e.to_string());
            if error.is_some() && session.is_some() {
                // An update can fail after changing RAM. Reload the last valid persisted state.
                drop(session.take());
                if let Some(root) = old_root {
                    session = cache::open(&root, &dir, false, &AtomicBool::new(false), &p).ok();
                }
            }
            let capacity = session
                .as_ref()
                .and_then(|s| retrotree::storage::volume_capacity(&s.scope.real_root));
            let cancelled = c.load(Ordering::Acquire) && error.is_some();
            let _ = tx.send(ResultData {
                cancelled,
                session,
                error,
                roots,
                capacity,
                operation_errors,
                operation_cancelled,
                smart_stats,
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
