use retrotree::filesystem::cache::{self, Session};
use retrotree::filesystem::scanner::ScanProgress;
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
    Compact,
}
pub struct ResultData {
    pub session: Option<Session>,
    pub error: Option<String>,
    pub roots: Vec<PathBuf>,
    pub capacity: Option<(u64, u64)>,
    pub cancelled: bool,
}
pub struct Worker {
    cancel: Arc<AtomicBool>,
    pub progress: Arc<Mutex<ScanProgress>>,
    rx: mpsc::Receiver<ResultData>,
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
    pub fn start(
        job: Job,
        mut session: Option<Session>,
        dir: PathBuf,
        mut roots: Vec<PathBuf>,
    ) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Mutex::new(ScanProgress::default()));
        let c = Arc::clone(&cancel);
        let p = Arc::clone(&progress);
        let (tx, rx) = mpsc::channel();
        let join = thread::spawn(move || {
            let old_root = session
                .as_ref()
                .filter(|s| s.is_persistent())
                .map(|s| s.scope.logical_root.clone());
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
            });
        });
        Self {
            cancel,
            progress,
            rx,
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
            }),
        }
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
