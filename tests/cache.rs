use retrotree::filesystem::cache::{self, Origin};
use retrotree::filesystem::scanner::ScanProgress;
use std::fs::{self, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, atomic::AtomicBool};
use std::time::{SystemTime, UNIX_EPOCH};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let p = std::env::temp_dir().join(format!(
            "retrotree-cache-test-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir(&p).unwrap();
        fs::create_dir(p.join("root")).unwrap();
        Self(p)
    }
    fn root(&self) -> PathBuf {
        self.0.join("root")
    }
    fn cache(&self) -> PathBuf {
        self.0.join("cache")
    }
    fn file(&self) -> PathBuf {
        fs::read_dir(self.cache())
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.extension().is_some_and(|e| e == "rtc"))
            .unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if self.0.parent() == Some(std::env::temp_dir().as_path())
            && self
                .0
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("retrotree-cache-test-"))
        {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}
fn open(f: &Fixture, rebuild: bool) -> std::io::Result<cache::Session> {
    cache::open(
        &f.root(),
        &f.cache(),
        rebuild,
        &AtomicBool::new(false),
        &Mutex::new(ScanProgress::default()),
    )
}

#[test]
fn load_without_scan_and_replay_selective_changes() {
    let f = Fixture::new();
    let dir = f.root().join("games");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("old.rom"), [0; 5]).unwrap();
    fs::write(dir.join("delete.rom"), [0; 7]).unwrap();
    let first = open(&f, false).unwrap();
    assert_eq!(first.origin, Origin::Scan);
    assert_eq!(first.index.nodes()[0].logical, 12);
    drop(first);
    // Changes are invisible on load until the branch is explicitly verified.
    fs::rename(dir.join("old.rom"), dir.join("renamed.rom")).unwrap();
    fs::remove_file(dir.join("delete.rom")).unwrap();
    fs::write(dir.join("新しい.rom"), [0; 13]).unwrap();
    let mut loaded = open(&f, false).unwrap();
    assert_eq!(loaded.origin, Origin::Cache);
    assert_eq!(loaded.consulted, 0);
    assert_eq!(loaded.index.nodes()[0].logical, 12);
    let cancel = AtomicBool::new(false);
    let progress = Mutex::new(ScanProgress::default());
    loaded
        .update(Path::new("games"), false, &cancel, &progress)
        .unwrap();
    assert_eq!(loaded.changes.added, 2);
    assert_eq!(loaded.changes.removed, 2);
    assert_eq!(loaded.index.nodes()[0].logical, 18);
    assert!(loaded.written_bytes > 0);
    loaded
        .update(Path::new("games"), false, &cancel, &progress)
        .unwrap();
    assert_eq!(loaded.written_bytes, 0);
    drop(loaded);
    let replay = open(&f, false).unwrap();
    assert_eq!(replay.index.nodes()[0].logical, 18);
    assert!(replay.index.find(Path::new("games/新しい.rom")).is_some());
    assert!(replay.index.find(Path::new("games/old.rom")).is_none());
}

#[test]
fn interrupted_tail_preserves_previous_commit() {
    let f = Fixture::new();
    fs::write(f.root().join("a"), [0; 4]).unwrap();
    drop(open(&f, false).unwrap());
    OpenOptions::new()
        .append(true)
        .open(f.file())
        .unwrap()
        .write_all(&[20, 0, 0, 0, 0, 0, 0, 0, 1, 2])
        .unwrap();
    let mut s = open(&f, false).unwrap();
    assert!(s.recovered_tail);
    assert_eq!(s.index.nodes()[0].logical, 4);
    fs::write(f.root().join("b"), [0; 3]).unwrap();
    s.update(
        Path::new(""),
        false,
        &AtomicBool::new(false),
        &Mutex::default(),
    )
    .unwrap();
    drop(s);
    assert_eq!(open(&f, false).unwrap().index.nodes()[0].logical, 7);
}

#[test]
fn corruption_and_version_require_explicit_rebuild() {
    let f = Fixture::new();
    fs::write(f.root().join("a"), [0; 4]).unwrap();
    drop(open(&f, false).unwrap());
    let path = f.file();
    let mut file = OpenOptions::new().write(true).open(&path).unwrap();
    file.seek(SeekFrom::Start(8)).unwrap();
    file.write_all(&999u32.to_le_bytes()).unwrap();
    drop(file);
    assert!(open(&f, false).is_err());
    drop(open(&f, true).unwrap());
    let file = OpenOptions::new().write(true).open(&path).unwrap();
    file.set_len(16).unwrap();
    assert!(open(&f, false).is_err());
    assert_eq!(open(&f, true).unwrap().index.nodes()[0].logical, 4);
}

#[test]
fn cancellation_and_independent_roots() {
    let f = Fixture::new();
    let cancelled = AtomicBool::new(true);
    assert!(cache::open(&f.root(), &f.cache(), false, &cancelled, &Mutex::default()).is_err());
    let s = open(&f, false).unwrap();
    assert!(
        cache::open(
            &f.root(),
            &f.cache(),
            false,
            &AtomicBool::new(false),
            &Mutex::default()
        )
        .is_err()
    );
    drop(s);
    let other = f.0.join("other");
    fs::create_dir(&other).unwrap();
    let s = cache::open(
        &other,
        &f.cache(),
        false,
        &AtomicBool::new(false),
        &Mutex::default(),
    )
    .unwrap();
    assert_eq!(s.origin, Origin::Scan);
    assert_eq!(
        fs::read_dir(f.cache())
            .unwrap()
            .filter(|e| e
                .as_ref()
                .unwrap()
                .path()
                .extension()
                .is_some_and(|x| x == "rtc"))
            .count(),
        2
    );
}

#[test]
fn recursive_branch_replaces_aggregates_and_long_names() {
    let f = Fixture::new();
    let dir = f.root().join("a");
    fs::create_dir_all(dir.join("deep")).unwrap();
    fs::write(dir.join("deep/old"), [0; 2]).unwrap();
    let mut s = open(&f, false).unwrap();
    fs::remove_file(dir.join("deep/old")).unwrap();
    fs::write(
        dir.join("deep")
            .join(format!("日本語_{}.rom", "x".repeat(100))),
        [0; 19],
    )
    .unwrap();
    s.update(
        Path::new("a"),
        true,
        &AtomicBool::new(false),
        &Mutex::default(),
    )
    .unwrap();
    assert_eq!(s.index.nodes()[0].logical, 19);
    drop(s);
    assert_eq!(open(&f, false).unwrap().index.nodes()[0].logical, 19);
}

#[test]
fn wrong_scope_and_checksum_are_rejected() {
    let f = Fixture::new();
    drop(open(&f, false).unwrap());
    let first = f.file();
    let other = f.0.join("other");
    fs::create_dir(&other).unwrap();
    let cancel = AtomicBool::new(false);
    let progress = Mutex::default();
    drop(cache::open(&other, &f.cache(), false, &cancel, &progress).unwrap());
    let second = fs::read_dir(f.cache())
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p != &first && p.extension().is_some_and(|e| e == "rtc"))
        .unwrap();
    fs::copy(&first, &second).unwrap();
    assert!(cache::open(&other, &f.cache(), false, &cancel, &progress).is_err());
    let mut bytes = fs::read(&first).unwrap();
    let n = bytes.len();
    bytes[n - 5] ^= 1;
    fs::write(first, bytes).unwrap();
    assert!(open(&f, false).is_err());
}

#[test]
fn cancelled_update_preserves_previous_index() {
    let f = Fixture::new();
    fs::create_dir(f.root().join("dir")).unwrap();
    let mut s = open(&f, false).unwrap();
    fs::write(f.root().join("dir/new"), [0; 9]).unwrap();
    assert!(
        s.update(
            Path::new("dir"),
            false,
            &AtomicBool::new(true),
            &Mutex::default()
        )
        .is_err()
    );
    assert_eq!(s.index.nodes()[0].logical, 0);
    drop(s);
    assert_eq!(open(&f, false).unwrap().index.nodes()[0].logical, 0);
}

#[test]
fn missing_branch_does_not_publish_partial_update() {
    let f = Fixture::new();
    fs::create_dir(f.root().join("dir")).unwrap();
    fs::write(f.root().join("dir/a"), [0; 6]).unwrap();
    let mut s = open(&f, false).unwrap();
    fs::rename(f.root().join("dir"), f.root().join("moved")).unwrap();
    assert!(
        s.update(
            Path::new("dir"),
            false,
            &AtomicBool::new(false),
            &Mutex::default()
        )
        .is_err()
    );
    assert_eq!(s.index.nodes()[0].logical, 6);
    drop(s);
    assert_eq!(open(&f, false).unwrap().index.nodes()[0].logical, 6);
}

#[test]
fn refuses_cache_inside_scanned_root_before_creation() {
    let f = Fixture::new();
    let inside = f.root().join("cache");
    assert!(
        cache::open(
            &f.root(),
            &inside,
            false,
            &AtomicBool::new(false),
            &Mutex::default()
        )
        .is_err()
    );
    assert!(!inside.exists());
}

#[test]
fn detects_same_size_metadata_change_without_parent_mtime() {
    let f = Fixture::new();
    let file = f.root().join("a");
    fs::write(&file, [0; 8]).unwrap();
    let mut s = open(&f, false).unwrap();
    let modified = UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
    fs::File::options()
        .write(true)
        .open(file)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    s.update(
        Path::new(""),
        false,
        &AtomicBool::new(false),
        &Mutex::default(),
    )
    .unwrap();
    assert_eq!(s.changes.modified, 1);
    assert!(s.written_bytes > 0);
}

#[test]
fn compaction_preserves_journal_state_without_scanning_root() {
    let f = Fixture::new();
    let file = f.root().join("a");
    fs::write(&file, [0; 1]).unwrap();
    let cancel = AtomicBool::new(false);
    let progress = Mutex::default();
    let mut s = open(&f, false).unwrap();
    for size in 2..=251 {
        fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_len(size)
            .unwrap();
        s.update(Path::new(""), false, &cancel, &progress).unwrap();
    }
    let full = s.last_full;
    let verified = s.last_verified;
    let node_verified = s.index.nodes()[0].verified_at;
    let original = fs::read(f.file()).unwrap();
    assert!(s.compact(&AtomicBool::new(true)).is_err());
    assert_eq!(fs::read(f.file()).unwrap(), original);
    let moved = f.0.join("moved");
    fs::rename(f.root(), &moved).unwrap();
    s.compact(&cancel).unwrap(); // The scanned root is unavailable.
    assert_eq!(s.consulted, 0);
    assert_eq!(s.last_full, full);
    assert_eq!(s.last_verified, verified);
    drop(s);
    fs::rename(moved, f.root()).unwrap();
    let loaded = open(&f, false).unwrap();
    assert_eq!(loaded.index.nodes()[0].logical, 251);
    assert_eq!(loaded.index.nodes()[0].verified_at, node_verified);
    assert_eq!(loaded.last_verified, verified);
}

#[test]
fn loads_version_one_base_and_upgrades_on_compaction() {
    let f = Fixture::new();
    fs::write(f.root().join("a"), [0; 8]).unwrap();
    drop(open(&f, false).unwrap());
    let path = f.file();
    let bytes = fs::read(&path).unwrap();
    let length = u64::from_le_bytes(bytes[12..20].try_into().unwrap()) as usize;
    let mut payload = bytes[20..20 + length].to_vec();
    let mut pos = 2; // platform and base tag
    let skip_blob = |p: &mut usize| {
        let len = u32::from_le_bytes(payload[*p..*p + 4].try_into().unwrap()) as usize;
        *p += 4 + len;
    };
    skip_blob(&mut pos); // volume
    pos += 8; // root identity
    skip_blob(&mut pos); // logical root
    skip_blob(&mut pos); // real root
    pos += 8; // last full scan
    payload.drain(pos..pos + 8); // v1 has no global verification timestamp
    let hash = payload.iter().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
    });
    let mut v1 = b"RTCACHE3".to_vec();
    v1.extend_from_slice(&1u32.to_le_bytes());
    v1.extend_from_slice(&(payload.len() as u64).to_le_bytes());
    v1.extend_from_slice(&payload);
    v1.extend_from_slice(&hash.to_le_bytes());
    v1.extend_from_slice(b"CMIT");
    fs::write(&path, v1).unwrap();
    let mut loaded = open(&f, false).unwrap();
    assert_eq!(loaded.index.nodes()[0].logical, 8);
    loaded.compact(&AtomicBool::new(false)).unwrap();
    drop(loaded);
    assert_eq!(&fs::read(path).unwrap()[8..12], &2u32.to_le_bytes());
}
