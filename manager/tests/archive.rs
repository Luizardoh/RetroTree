use flate2::{Compression, write::GzEncoder};
use retrotree_manager::{archive, contracts::*, journal};
use serde_json::json;
use std::{fs, io::Write, path::PathBuf};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        loop {
            let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let p = std::env::temp_dir()
                .join(format!("retrotree-archive-test-{}-{n}", std::process::id()));
            match fs::create_dir(&p) {
                Ok(()) => return Self(p),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("no se pudo crear fixture temporal: {e}"),
            }
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if self
            .0
            .canonicalize()
            .ok()
            .and_then(|p| p.parent().map(|p| p.to_owned()))
            == std::env::temp_dir().canonicalize().ok()
        {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}
fn make(f: &Fixture, hostile: bool) -> (PathBuf, Package) {
    let mut elf = vec![0u8; 64];
    elf[..6].copy_from_slice(b"\x7fELF\x02\x01");
    elf[18..20].copy_from_slice(&183u16.to_le_bytes());
    let files: Vec<(&str, Vec<u8>)> = vec![
        ("retrotree", elf),
        (
            "RetroTree.sh",
            include_bytes!("../../packaging/rocknix/RetroTree.sh").to_vec(),
        ),
        (
            "090-retrotree",
            include_bytes!("../../packaging/rocknix/090-retrotree").to_vec(),
        ),
    ];
    let manifest = json!({"format_version":1,"version":"1.0.0","platform":"rocknix","architecture":"aarch64",
        "compatibility":{"integration":"rocknix-autostart-v1"},
        "files":files.iter().map(|(n,b)|json!({"path":n,"size":b.len(),"sha256":journal::digest(b)})).collect::<Vec<_>>()});
    let gz = GzEncoder::new(Vec::new(), Compression::default());
    let mut tar = tar::Builder::new(gz);
    let mut append = |name: &str, data: &[u8]| {
        let mut h = tar::Header::new_ustar();
        h.set_size(data.len() as u64);
        h.set_mode(0o755);
        h.as_mut_bytes()[..name.len()].copy_from_slice(name.as_bytes());
        h.set_cksum();
        tar.append(&h, data).unwrap();
    };
    append("manifest.json", &serde_json::to_vec(&manifest).unwrap());
    for (n, b) in &files {
        append(n, b);
    }
    if hostile {
        append("../escape", b"bad");
    }
    let compressed = tar.into_inner().unwrap().finish().unwrap();
    let name = "retrotree-v1.0.0-rocknix-arm64.tar.gz";
    let path = f.0.join(name);
    fs::File::create(&path)
        .unwrap()
        .write_all(&compressed)
        .unwrap();
    fs::write(
        archive::checksum_sidecar(&path),
        format!("{}  {name}\n", journal::digest(&compressed)),
    )
    .unwrap();
    let p = Package {
        id: path.to_string_lossy().into_owned(),
        version: "1.0.0".into(),
        origin: Origin::Local,
    };
    (path, p)
}
#[test]
fn accepts_valid_and_rejects_traversal() {
    for hostile in [false, true] {
        let f = Fixture::new();
        let (path, p) = make(&f, hostile);
        let result = archive::verify_file(&path, &p, &Cancellation::default(), &|_| {});
        assert_eq!(result.is_err(), hostile);
    }
}
#[test]
fn rejects_wrong_checksum_and_cancellation() {
    let f = Fixture::new();
    let (path, p) = make(&f, false);
    fs::write(archive::checksum_sidecar(&path), b"bad wrong").unwrap();
    assert!(archive::verify_file(&path, &p, &Cancellation::default(), &|_| {}).is_err());
    let c = Cancellation::default();
    c.cancel();
    assert!(archive::verify_file(&path, &p, &c, &|_| {}).is_err());
}

#[test]
fn rejects_hidden_data_after_tar_end() {
    let f = Fixture::new();
    let (path, p) = make(&f, false);
    let mut extra = GzEncoder::new(Vec::new(), Compression::default());
    extra.write_all(b"hidden content").unwrap();
    let mut bytes = fs::read(&path).unwrap();
    bytes.extend(extra.finish().unwrap());
    fs::write(&path, &bytes).unwrap();
    let name = path.file_name().unwrap().to_str().unwrap();
    fs::write(
        archive::checksum_sidecar(&path),
        format!("{}  {name}\n", journal::digest(&bytes)),
    )
    .unwrap();
    assert!(archive::verify_file(&path, &p, &Cancellation::default(), &|_| {}).is_err());
}
