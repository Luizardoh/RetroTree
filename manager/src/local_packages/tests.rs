use super::*;
use flate2::{Compression, write::GzEncoder};
use serde_json::json;

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "retrotree-packages-test-{}-{}-{}",
            std::process::id(),
            now(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn store(&self) -> Store {
        Store::new(&self.0)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let resolved = self.0.canonicalize().unwrap();
        assert_eq!(
            resolved.parent(),
            Some(std::env::temp_dir().canonicalize().unwrap().as_path())
        );
        assert!(
            resolved
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("retrotree-packages-test-")
        );
        std::fs::remove_dir_all(resolved).unwrap();
    }
}
pub(crate) fn bundle(version: &str) -> (Version, Vec<u8>, Vec<u8>) {
    let v = Version::parse(version).unwrap();
    let mut elf = vec![0u8; 64];
    elf[..6].copy_from_slice(b"\x7fELF\x02\x01");
    elf[18..20].copy_from_slice(&183u16.to_le_bytes());
    let files = [
        ("retrotree", elf.as_slice()),
        (
            "RetroTree.sh",
            include_bytes!("../../../packaging/rocknix/RetroTree.sh").as_slice(),
        ),
        (
            "090-retrotree",
            include_bytes!("../../../packaging/rocknix/090-retrotree").as_slice(),
        ),
    ];
    let manifest = json!({"format_version":1,"version":version,"platform":"rocknix","architecture":"aarch64",
        "compatibility":{"integration":"rocknix-autostart-v1"},
        "files":files.iter().map(|(n,b)|json!({"path":n,"size":b.len(),"sha256":journal::digest(b)})).collect::<Vec<_>>()});
    let mut tar = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::default()));
    for (name, bytes) in std::iter::once(("manifest.json", serde_json::to_vec(&manifest).unwrap()))
        .chain(files.iter().map(|(n, b)| (*n, b.to_vec())))
    {
        let mut header = tar::Header::new_ustar();
        header.set_size(bytes.len() as u64);
        header.set_mode(0o755);
        header.set_cksum();
        tar.append_data(&mut header, name, bytes.as_slice())
            .unwrap();
    }
    let bytes = tar.into_inner().unwrap().finish().unwrap();
    let sum = format!(
        "{}  {}\n",
        journal::digest(&bytes),
        archive::package_name(&v)
    )
    .into_bytes();
    (v, bytes, sum)
}
fn ingest(store: &Store, version: &str) -> Package {
    let (v, data, checksum) = bundle(version);
    store
        .fetch(&v, &Cancellation::default(), &|_| {}, || {
            Ok(Download {
                checksum,
                total: Some(data.len() as u64),
                input: Box::new(std::io::Cursor::new(data)),
            })
        })
        .unwrap()
}
#[test]
fn reuse_verifies_before_any_network_and_rejects_corruption() {
    let f = Fixture::new();
    let store = f.store();
    let p = ingest(&store, "1.0.0");
    let v = Version::parse(&p.version).unwrap();
    assert_eq!(
        store
            .fetch(&v, &Cancellation::default(), &|_| {}, || panic!(
                "network used"
            ))
            .unwrap(),
        p
    );
    std::fs::write(&p.id, b"corrupt").unwrap();
    assert!(
        store
            .fetch(&v, &Cancellation::default(), &|_| {}, || panic!(
                "network used"
            ))
            .is_err()
    );
}
#[test]
fn retention_and_deletion_preserve_unmanaged_and_installed_files() {
    let f = Fixture::new();
    let store = f.store();
    let old = ingest(&store, "1.0.0");
    let mid = ingest(&store, "1.1.0");
    let new = ingest(&store, "1.2.0");
    let external = ingest(&store, "2.0.0");
    let area = store.area(false).unwrap().unwrap();
    area.remove(&receipt(&store.name(&external).unwrap()))
        .unwrap();
    for path in ["retrotree", "cache", "preferences.json"] {
        std::fs::write(f.0.join(path), b"preserve").unwrap();
    }
    store
        .retain(Retention::TwoNewest, "1.1.0", || Ok(()))
        .unwrap();
    assert!(!Path::new(&old.id).exists());
    assert!(!Path::new(&mid.id).exists());
    assert!(Path::new(&new.id).exists());
    assert!(Path::new(&external.id).exists());
    assert!(store.delete(&external, || Ok(())).is_err());
    store
        .retain(Retention::Installed, "1.2.0", || Ok(()))
        .unwrap();
    assert!(store.delete(&new, || Err("recuperación".into())).is_err());
    store.delete(&new, || Ok(())).unwrap();
    for path in ["retrotree", "cache", "preferences.json"] {
        assert_eq!(std::fs::read(f.0.join(path)).unwrap(), b"preserve");
    }
    store.register(&external).unwrap();
    store
        .retain(Retention::DeleteAfterInstall, "2.0.0", || Ok(()))
        .unwrap();
    assert!(!Path::new(&external.id).exists());
}
#[test]
fn active_lease_blocks_delete_and_fetch() {
    let f = Fixture::new();
    let store = f.store();
    let p = ingest(&store, "1.0.0");
    let verified = store.verify(&p, &Cancellation::default(), &|_| {}).unwrap();
    assert!(store.delete(&p, || Ok(())).is_err());
    assert!(
        store
            .fetch(
                &Version::parse("1.0.0").unwrap(),
                &Cancellation::default(),
                &|_| {},
                || panic!()
            )
            .is_err()
    );
    drop(verified);
    store.delete(&p, || Ok(())).unwrap();
}
#[test]
fn delete_after_install_only_removes_the_installed_package() {
    let f = Fixture::new();
    let store = f.store();
    let old = ingest(&store, "1.0.0");
    let new = ingest(&store, "2.0.0");
    store.retain(Retention::All, "2.0.0", || Ok(())).unwrap();
    assert!(Path::new(&old.id).exists() && Path::new(&new.id).exists());
    store
        .retain(Retention::DeleteAfterInstall, "2.0.0", || Ok(()))
        .unwrap();
    assert!(Path::new(&old.id).exists());
    assert!(!Path::new(&new.id).exists());
}
#[test]
fn changed_auxiliaries_and_unregistered_paths_are_never_removed() {
    let f = Fixture::new();
    let store = f.store();
    let p = ingest(&store, "1.0.0");
    let path = PathBuf::from(&p.id);
    let checksum = archive::checksum_sidecar(&path);
    std::fs::write(&checksum, b"changed").unwrap();
    assert!(store.delete(&p, || Ok(())).is_err());
    store
        .retain(Retention::DeleteAfterInstall, "1.0.0", || Ok(()))
        .unwrap();
    assert!(path.exists() && checksum.exists());
    let mut outside = p.clone();
    outside.id =
        f.0.join("retrotree-v1.0.0-rocknix-arm64.tar.gz")
            .to_string_lossy()
            .into_owned();
    assert!(store.delete(&outside, || Ok(())).is_err());
}
#[test]
fn interrupted_download_and_abandoned_cleanup_are_scoped() {
    struct Broken(bool);
    impl Read for Broken {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            if self.0 {
                return Err(std::io::Error::other("interrupted"));
            }
            self.0 = true;
            b[0] = 1;
            Ok(1)
        }
    }
    let f = Fixture::new();
    let store = f.store();
    let v = Version::parse("1.0.0").unwrap();
    assert!(
        store
            .fetch(&v, &Cancellation::default(), &|_| {}, || Ok(Download {
                checksum: vec![],
                total: None,
                input: Box::new(Broken(false)),
            }))
            .is_err()
    );
    let a = store.area(false).unwrap().unwrap();
    let created = now() - PART_AGE - 1;
    let part = format!(".retrotree-download-{created}-123-0.part");
    a.create(&part, b"partial").unwrap();
    a.create(
        &format!("{part}.owner.json"),
        &serde_json::to_vec(&PartialOwner {
            format: 1,
            name: part.clone(),
            created,
        })
        .unwrap(),
    )
    .unwrap();
    a.create(".retrotree-download-foreign.part", b"foreign")
        .unwrap();
    assert_eq!(store.clean_partials().unwrap(), 1);
    assert!(
        a.open_file(".retrotree-download-foreign.part", 0)
            .unwrap()
            .is_some()
    );
}
#[cfg(unix)]
#[test]
fn symlinks_and_hardlinks_cannot_be_deleted() {
    use std::os::unix::fs::symlink;
    let f = Fixture::new();
    let store = f.store();
    let p = ingest(&store, "1.0.0");
    let target = f.0.join("unrelated");
    std::fs::write(&target, b"keep").unwrap();
    std::fs::remove_file(&p.id).unwrap();
    symlink(&target, &p.id).unwrap();
    assert!(store.delete(&p, || Ok(())).is_err());
    assert_eq!(std::fs::read(target).unwrap(), b"keep");
}

#[test]
fn insufficient_space_is_reported() {
    assert!(require_space(1024, 1024).is_ok());
    assert!(
        require_space(1023, 1024)
            .unwrap_err()
            .contains("Espacio insuficiente")
    );
}
