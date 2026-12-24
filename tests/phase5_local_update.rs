use retrotree::filesystem::cache;
use retrotree::filesystem::scanner::ScanProgress;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, atomic::AtomicBool};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("retrotree-phase5-{}-{nonce}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        Self(root)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn localized_recursive_update_reconciles_and_persists_without_full_scan() {
    let fixture = Fixture::new();
    let root = fixture.0.join("roms");
    std::fs::create_dir(&root).unwrap();
    for group in 0..6 {
        let directory = root.join(format!("group-{group}"));
        std::fs::create_dir(&directory).unwrap();
        for item in 0..200 {
            std::fs::write(
                directory.join(format!("{item:04}.rom")),
                vec![group as u8; 128],
            )
            .unwrap();
        }
    }
    let cache_path = fixture.0.join("local-cache");
    let cancel = AtomicBool::new(false);
    let progress = Mutex::new(ScanProgress::default());
    drop(cache::open(&root, &cache_path, false, &cancel, &progress).unwrap());
    std::fs::remove_file(root.join("group-0/0000.rom")).unwrap();
    std::fs::write(root.join("group-0/new.rom"), b"new item").unwrap();

    let mut local = cache::open(&root, &cache_path, false, &cancel, &progress).unwrap();
    let (mut local_times, mut full_times) = (Vec::new(), Vec::new());
    let (mut local_entries, mut full_entries) = (0u64, 0u64);
    for trial in 0..3 {
        std::fs::write(
            root.join("group-0").join(format!("trial-{trial}.rom")),
            b"trial",
        )
        .unwrap();
        let local_start = Instant::now();
        local
            .update(Path::new("group-0"), true, &cancel, &progress)
            .unwrap();
        local_times.push(local_start.elapsed().as_micros());
        local_entries = local.consulted;

        let full_cache = fixture.0.join(format!("full-cache-{trial}"));
        let full_start = Instant::now();
        let full = cache::open(&root, &full_cache, false, &cancel, &progress).unwrap();
        full_times.push(full_start.elapsed().as_micros());
        full_entries = full.consulted;
        assert!(full.index.find(Path::new("group-0/0000.rom")).is_none());
        assert!(full.index.find(Path::new("group-0/new.rom")).is_some());
    }
    assert!(local.index.find(Path::new("group-0/0000.rom")).is_none());
    assert!(local.index.find(Path::new("group-0/new.rom")).is_some());
    assert!(
        local_entries < full_entries,
        "localized {local_entries}, full {full_entries}"
    );
    let median = |samples: &mut Vec<u128>| {
        samples.sort_unstable();
        samples[samples.len() / 2]
    };
    let local_median = median(&mut local_times);
    let full_median = median(&mut full_times);
    drop(local);
    let reopened = cache::open(&root, &cache_path, false, &cancel, &progress).unwrap();
    assert!(reopened.index.find(Path::new("group-0/new.rom")).is_some());
    println!(
        "PHASE5_LOCAL_UPDATE localized_entries={local_entries} localized_median_us={local_median} full_entries={full_entries} full_median_us={full_median}"
    );
}
