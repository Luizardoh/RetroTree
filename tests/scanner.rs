use retrotree::filesystem::index::NONE;
use retrotree::filesystem::scanner::{ScanLimits, ScanStatus, spawn_scan, start_scan};
use retrotree::storage::{DirectoryReader, Entry, EntryKind, FileIdentity, StorageAdapter};
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Barrier};
use std::time::{SystemTime, UNIX_EPOCH};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("retrotree-test-{}-{nonce}", std::process::id()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // Only the unique directory created by this fixture is removed.
        if self
            .0
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with("retrotree-test-"))
            && self.0.parent() == Some(std::env::temp_dir().as_path())
        {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

#[test]
fn scans_explicit_fixture_and_aggregates() {
    let fixture = Fixture::new();
    std::fs::create_dir(fixture.0.join("games")).unwrap();
    std::fs::write(fixture.0.join("games/a.rom"), [0; 7]).unwrap();
    std::fs::write(fixture.0.join("b.rom"), [0; 11]).unwrap();
    let result = start_scan(fixture.0.clone(), ScanLimits::default())
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(result.status, ScanStatus::Complete);
    let nodes = result.index.nodes();
    assert_eq!(nodes.len(), 4);
    assert_eq!(nodes[0].logical, 18);
    assert_eq!(nodes[0].parent, NONE);
    assert!(nodes.iter().all(|node| node.complete));
    assert_eq!(result.progress.entries, 3);
    assert_eq!(result.progress.files, 2);
    assert_eq!(
        result.progress.allocated_bytes_seen.is_some(),
        cfg!(target_os = "linux")
    );
}

struct ErrorStorage;
struct ErrorReader(usize);

impl StorageAdapter for ErrorStorage {
    fn open_directory(&self, _: &Path) -> io::Result<Box<dyn DirectoryReader>> {
        Ok(Box::new(ErrorReader(0)))
    }
}

impl DirectoryReader for ErrorReader {
    fn next_entry(&mut self) -> io::Result<Option<Entry>> {
        if self.0 < 4 {
            self.0 += 1;
            Ok(Some(Entry::unknown(format!("unknown{}", self.0).into())))
        } else {
            Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "fixture error",
            ))
        }
    }
}

#[test]
fn errors_are_partial_and_samples_are_bounded() {
    let limits = ScanLimits {
        max_errors: 2,
        ..ScanLimits::default()
    };
    let result = spawn_scan("mock".into(), limits, || Ok(Box::new(ErrorStorage)))
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(result.status, ScanStatus::Partial);
    assert_eq!(result.progress.errors, 5);
    assert_eq!(result.issues.len(), 2);
    assert!(!result.index.nodes()[0].complete);
}

#[test]
fn limits_leave_an_explicit_partial_index() {
    let fixture = Fixture::new();
    for i in 0..5 {
        std::fs::write(fixture.0.join(format!("{i}")), []).unwrap();
    }
    let limits = ScanLimits {
        max_nodes: 3,
        ..ScanLimits::default()
    };
    let result = start_scan(fixture.0.clone(), limits)
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(result.status, ScanStatus::Partial);
    assert!(!result.index.nodes()[0].complete);
    assert_eq!(result.index.nodes().len(), 3);
}

#[test]
fn depth_limit_preserves_known_sizes_and_marks_ancestors() {
    let fixture = Fixture::new();
    std::fs::create_dir_all(fixture.0.join("a/b")).unwrap();
    std::fs::write(fixture.0.join("a/file"), [0; 9]).unwrap();
    std::fs::write(fixture.0.join("a/b/hidden"), [0; 12]).unwrap();
    let limits = ScanLimits {
        max_depth: 1,
        ..ScanLimits::default()
    };
    let result = start_scan(fixture.0.clone(), limits)
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(result.status, ScanStatus::Partial);
    assert_eq!(result.index.nodes()[0].logical, 9);
    assert!(!result.index.nodes()[0].complete);
    assert!(
        result
            .index
            .nodes()
            .iter()
            .enumerate()
            .any(|(id, _)| { result.index.relative_path(id as u32) == Path::new("a").join("b") })
    );
}

struct Mock {
    barrier: Option<Arc<Barrier>>,
}
struct Reader {
    entries: std::vec::IntoIter<Entry>,
    barrier: Option<Arc<Barrier>>,
}
impl StorageAdapter for Mock {
    fn can_identify_hardlinks(&self) -> bool {
        true
    }

    fn open_directory(&self, path: &Path) -> io::Result<Box<dyn DirectoryReader>> {
        assert!(path.as_os_str().is_empty());
        let make = |name: &str, kind| Entry {
            name: name.into(),
            kind,
            logical: Some(10),
            allocated: Some(512),
            identity: Some(FileIdentity { volume: 1, file: 2 }),
            links: Some(2),
            modified_seconds: None,
        };
        Ok(Box::new(Reader {
            entries: vec![
                make("a", EntryKind::File),
                make("b", EntryKind::File),
                make("link", EntryKind::Link),
                make("mount", EntryKind::Boundary),
            ]
            .into_iter(),
            barrier: self.barrier.clone(),
        }))
    }
}
impl DirectoryReader for Reader {
    fn next_entry(&mut self) -> io::Result<Option<Entry>> {
        if let Some(barrier) = self.barrier.take() {
            barrier.wait();
            barrier.wait();
        }
        Ok(self.entries.next())
    }
}

#[test]
fn deduplicates_hardlinks_and_does_not_enter_boundaries() {
    let result = spawn_scan(OsString::from("mock"), ScanLimits::default(), || {
        Ok(Box::new(Mock { barrier: None }))
    })
    .unwrap()
    .wait()
    .unwrap();
    assert_eq!(result.status, ScanStatus::Partial);
    assert_eq!(result.index.nodes()[0].logical, 10);
    assert!(result.hardlink_deduplication);
    assert_eq!(result.progress.directories, 1);
    assert_eq!(
        result.index.nodes().iter().filter(|n| !n.counted).count(),
        1
    );
}

#[test]
fn cancellation_returns_partial_data_without_blocking_caller() {
    let barrier = Arc::new(Barrier::new(2));
    let worker = Arc::clone(&barrier);
    let handle = spawn_scan("mock".into(), ScanLimits::default(), move || {
        Ok(Box::new(Mock {
            barrier: Some(worker),
        }))
    })
    .unwrap();
    barrier.wait();
    handle.cancel();
    barrier.wait();
    let result = handle.wait().unwrap();
    assert_eq!(result.status, ScanStatus::Cancelled);
    assert!(!result.index.nodes()[0].complete);
}

#[test]
fn rejects_relative_and_volume_roots() {
    let result = start_scan(PathBuf::from("relative"), ScanLimits::default())
        .unwrap()
        .wait();
    assert!(result.is_err());
    #[cfg(windows)]
    assert!(
        start_scan(PathBuf::from("C:\\"), ScanLimits::default())
            .unwrap()
            .wait()
            .is_err()
    );
}

#[cfg(unix)]
#[test]
fn native_names_and_symlinks_are_not_followed() {
    use std::os::unix::ffi::OsStringExt;
    use std::os::unix::fs::symlink;
    let fixture = Fixture::new();
    let name = OsString::from_vec(vec![b'x', 0xff]);
    std::fs::write(fixture.0.join(&name), [1]).unwrap();
    symlink(&fixture.0, fixture.0.join("cycle")).unwrap();
    let result = start_scan(fixture.0.clone(), ScanLimits::default())
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(result.index.nodes().len(), 3);
    assert!(result.index.nodes().iter().any(|n| n.name == name));
    assert!(
        result
            .index
            .nodes()
            .iter()
            .any(|n| n.kind == EntryKind::Link)
    );
}
