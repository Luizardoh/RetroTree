use super::index::{DirectorySummary, Index, NodeId};
use crate::storage::{self, EntryKind, StorageAdapter};
use std::collections::HashSet;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy)]
pub struct ScanLimits {
    pub max_nodes: u32,
    pub max_depth: usize,
    pub max_errors: usize,
}

impl Default for ScanLimits {
    fn default() -> Self {
        Self {
            max_nodes: 2_000_000,
            max_depth: 256,
            max_errors: 32,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ScanProgress {
    pub entries: u64,
    pub files: u64,
    pub directories: u64,
    pub logical_bytes_seen: u64,
    pub allocated_bytes_seen: Option<u64>,
    pub errors: u64,
    pub current_directory: PathBuf,
    pub current_reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanStatus {
    Complete,
    Partial,
    Cancelled,
}

#[derive(Debug)]
pub struct ScanIssue {
    pub relative_path: PathBuf,
    pub message: String,
}

#[derive(Debug)]
pub struct ScanResult {
    pub index: Index,
    pub status: ScanStatus,
    pub progress: ScanProgress,
    pub issues: Vec<ScanIssue>,
    /// False means logical totals may count hardlinked files more than once.
    pub hardlink_deduplication: bool,
    pub top_directories: Vec<DirectorySummary>,
}

/// Poll from the UI thread. Dropping the handle requests cancellation without joining.
pub struct ScanHandle {
    cancel: Arc<AtomicBool>,
    progress: Arc<Mutex<ScanProgress>>,
    result: mpsc::Receiver<io::Result<ScanResult>>,
}

impl ScanHandle {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
    }

    pub fn progress(&self) -> ScanProgress {
        self.progress
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn try_result(&self) -> Option<io::Result<ScanResult>> {
        match self.result.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                Some(Err(io::Error::other("scan worker stopped")))
            }
        }
    }

    /// Blocking helper for tests and command-line benchmarks. Never call on the SDL thread.
    pub fn wait(self) -> io::Result<ScanResult> {
        self.result
            .recv()
            .map_err(|_| io::Error::other("scan worker stopped"))?
    }
}

impl Drop for ScanHandle {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// All filesystem access, including root resolution, happens on the worker.
pub fn start_scan(root: PathBuf, limits: ScanLimits) -> io::Result<ScanHandle> {
    let name = root.file_name().unwrap_or_default().to_os_string();
    spawn_scan(name, limits, move || storage::open_root(&root))
}

pub fn spawn_scan<F>(name: OsString, limits: ScanLimits, open: F) -> io::Result<ScanHandle>
where
    F: FnOnce() -> io::Result<Box<dyn StorageAdapter>> + Send + 'static,
{
    if limits.max_nodes == 0 || limits.max_nodes == u32::MAX {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid node limit",
        ));
    }
    let cancel = Arc::new(AtomicBool::new(false));
    let progress = Arc::new(Mutex::new(ScanProgress::default()));
    let (sender, result) = mpsc::channel();
    let worker_cancel = Arc::clone(&cancel);
    let worker_progress = Arc::clone(&progress);
    thread::Builder::new()
        .name("retrotree-scan".into())
        .spawn(move || {
            let outcome = open().and_then(|adapter| {
                scan(
                    adapter.as_ref(),
                    name,
                    limits,
                    &worker_cancel,
                    &worker_progress,
                )
            });
            let _ = sender.send(outcome);
        })?;
    Ok(ScanHandle {
        cancel,
        progress,
        result,
    })
}

pub(crate) fn scan(
    adapter: &dyn StorageAdapter,
    name: OsString,
    limits: ScanLimits,
    cancel: &AtomicBool,
    shared: &Mutex<ScanProgress>,
) -> io::Result<ScanResult> {
    let mut index = Index::new(name);
    let mut pending: Vec<(NodeId, usize)> = vec![(0, 0)];
    let mut seen_links = HashSet::new();
    let mut issues = Vec::new();
    let mut progress = ScanProgress {
        allocated_bytes_seen: adapter.supports_allocated_sizes().then_some(0),
        ..ScanProgress::default()
    };
    let mut status = ScanStatus::Complete;
    let mut last_report = Instant::now();

    'walk: while let Some((id, depth)) = pending.pop() {
        if cancel.load(Ordering::Acquire) {
            status = ScanStatus::Cancelled;
            break;
        }
        let path = index
            .relative_path(id)
            .ok_or_else(|| io::Error::other("invalid node ancestry in scan index"))?;
        progress.current_directory.clone_from(&path);
        let before = adapter.directory_stamp(&path);
        let mut reader = match adapter.open_directory(&path) {
            Ok(reader) => reader,
            Err(error) => {
                issue(
                    &mut index,
                    id,
                    &path,
                    error.to_string(),
                    &mut issues,
                    limits,
                    &mut progress,
                );
                status = ScanStatus::Partial;
                continue;
            }
        };
        progress.directories += 1;
        loop {
            if cancel.load(Ordering::Acquire) {
                status = ScanStatus::Cancelled;
                break 'walk;
            }
            let entry = match reader.next_entry() {
                Ok(Some(entry)) => entry,
                Ok(None) => break,
                Err(error) => {
                    issue(
                        &mut index,
                        id,
                        &path,
                        error.to_string(),
                        &mut issues,
                        limits,
                        &mut progress,
                    );
                    status = ScanStatus::Partial;
                    break;
                }
            };
            if index.nodes().len() >= limits.max_nodes as usize {
                issue(
                    &mut index,
                    id,
                    &path,
                    "node limit".into(),
                    &mut issues,
                    limits,
                    &mut progress,
                );
                status = ScanStatus::Partial;
                break 'walk;
            }
            // Reject invalid names supplied by an adapter before constructing paths.
            if entry.name.is_empty()
                || !matches!(
                    std::path::Path::new(&entry.name).components().next(),
                    Some(std::path::Component::Normal(_))
                )
                || std::path::Path::new(&entry.name).components().count() != 1
            {
                issue(
                    &mut index,
                    id,
                    &path,
                    "invalid entry name".into(),
                    &mut issues,
                    limits,
                    &mut progress,
                );
                status = ScanStatus::Partial;
                continue;
            }
            let counted = if entry.kind == EntryKind::File && entry.links.is_some_and(|n| n > 1) {
                entry
                    .identity
                    .is_none_or(|identity| seen_links.insert(identity))
            } else {
                true
            };
            progress.entries += 1;
            if entry.kind == EntryKind::File {
                progress.files += 1;
            }
            if counted && entry.kind == EntryKind::File {
                progress.logical_bytes_seen = progress
                    .logical_bytes_seen
                    .saturating_add(entry.logical.unwrap_or(0));
                progress.allocated_bytes_seen = progress
                    .allocated_bytes_seen
                    .and_then(|a| entry.allocated.and_then(|b| a.checked_add(b)));
            }
            let kind = entry.kind;
            let child = index.add(id, entry, counted);
            if matches!(kind, EntryKind::Unknown | EntryKind::Boundary) {
                let child_path = index
                    .relative_path(child)
                    .ok_or_else(|| io::Error::other("invalid child ancestry in scan index"))?;
                issue(
                    &mut index,
                    child,
                    &child_path,
                    format!("{kind:?}"),
                    &mut issues,
                    limits,
                    &mut progress,
                );
                status = ScanStatus::Partial;
            } else if kind == EntryKind::Directory {
                if depth >= limits.max_depth {
                    let child_path = index
                        .relative_path(child)
                        .ok_or_else(|| io::Error::other("invalid child ancestry in scan index"))?;
                    issue(
                        &mut index,
                        child,
                        &child_path,
                        "depth limit".into(),
                        &mut issues,
                        limits,
                        &mut progress,
                    );
                    status = ScanStatus::Partial;
                } else {
                    pending.push((child, depth + 1));
                }
            }
            if last_report.elapsed() >= Duration::from_millis(50) {
                *shared.lock().unwrap_or_else(|e| e.into_inner()) = progress.clone();
                last_report = Instant::now();
            }
        }
        drop(reader);
        if let Ok(Some(stamp)) = before
            && adapter.directory_stamp(&path).ok().flatten() != Some(stamp)
        {
            issue(
                &mut index,
                id,
                &path,
                "directory changed during scan".into(),
                &mut issues,
                limits,
                &mut progress,
            );
            status = ScanStatus::Partial;
        }
    }
    if status == ScanStatus::Cancelled || !pending.is_empty() {
        // No unfinished branch may be presented as complete.
        for id in 0..index.nodes().len() {
            if index.nodes()[id].kind == EntryKind::Directory {
                index.mark_incomplete(id as NodeId, "scan_cancelled_or_unfinished_work");
            }
        }
    }
    index.aggregate();
    if !index.nodes()[0].complete && status == ScanStatus::Complete {
        status = ScanStatus::Partial;
    }
    *shared.lock().unwrap_or_else(|e| e.into_inner()) = progress.clone();
    let top_directories = index.top_directories(6);
    Ok(ScanResult {
        index,
        status,
        progress,
        issues,
        hardlink_deduplication: adapter.can_identify_hardlinks(),
        top_directories,
    })
}

fn issue(
    index: &mut Index,
    id: NodeId,
    path: &Path,
    message: String,
    issues: &mut Vec<ScanIssue>,
    limits: ScanLimits,
    progress: &mut ScanProgress,
) {
    index.mark_incomplete(id, &message);
    progress.errors += 1;
    if issues.len() < limits.max_errors {
        if std::env::var_os("RETROTREE_SMART_TRACE").is_some() {
            eprintln!(
                "RETROTREE_SMART_TRACE scan_issue path={} reason={message}",
                path.display()
            );
        }
        issues.push(ScanIssue {
            relative_path: path.to_path_buf(),
            message,
        });
    }
}
