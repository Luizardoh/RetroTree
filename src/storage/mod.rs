//! Platform boundary. Paths passed to adapters are relative to an explicit root.
use std::ffi::OsString;
use std::io;
use std::path::{Component, Path};
use std::sync::atomic::AtomicBool;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(target_os = "linux", test))]
mod mounts;
#[cfg(windows)]
mod windows;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Directory,
    File,
    Link,
    Special,
    Boundary,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FileIdentity {
    pub volume: u64,
    pub file: u64,
}

/// Confidence available for comparing entry identities across cache sessions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentityReliability {
    /// The adapter documents stability across independent mounts of the same scope.
    Persistent,
    /// IDs are useful only while the same mount instance remains active.
    MountSession,
    /// IDs may be reassigned between mount sessions even for unchanged paths.
    VolatileAcrossMounts,
    /// The adapter cannot establish an identity policy.
    Unknown,
}

/// Root-level identity context. It is queried once per storage operation, never
/// once per directory entry. `mount_session` is an observation token, not a
/// security credential and not a globally unique mount identifier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityContext {
    pub reliability: IdentityReliability,
    pub mount_session: Option<MountSessionToken>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MountSessionToken {
    pub process_epoch: u128,
    pub boot_id: String,
    pub mount_namespace_device: u64,
    pub mount_namespace_inode: u64,
    pub mount_id: u64,
    pub device: u64,
}

impl IdentityContext {
    pub fn unknown() -> Self {
        Self {
            reliability: IdentityReliability::Unknown,
            mount_session: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: OsString,
    pub kind: EntryKind,
    pub logical: Option<u64>,
    pub allocated: Option<u64>,
    pub identity: Option<FileIdentity>,
    pub links: Option<u64>,
    pub modified_ns: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteTarget {
    pub path: std::path::PathBuf,
    pub kind: EntryKind,
    pub identity: Option<FileIdentity>,
    pub modified_ns: Option<u64>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct DeleteProgress {
    pub files: u64,
    pub directories: u64,
    pub logical_bytes: u128,
    pub allocated_bytes: Option<u128>,
}

impl Entry {
    pub fn unknown(name: OsString) -> Self {
        Self {
            name,
            kind: EntryKind::Unknown,
            logical: None,
            allocated: None,
            identity: None,
            links: None,
            modified_ns: None,
        }
    }
}

pub trait DirectoryReader {
    fn next_entry(&mut self) -> io::Result<Option<Entry>>;
}

/// Implementations must not intentionally follow links or cross volume boundaries.
pub trait StorageAdapter: Send {
    /// Returns root/mount identity evidence for the current operation.
    fn identity_context(&self) -> IdentityContext {
        IdentityContext::unknown()
    }

    fn open_directory(&self, relative: &Path) -> io::Result<Box<dyn DirectoryReader>>;

    /// A change hint for the opened directory, never proof of subtree freshness.
    fn directory_stamp(&self, _relative: &Path) -> io::Result<Option<u128>> {
        Ok(None)
    }

    /// True only when file identities and link counts are available.
    fn can_identify_hardlinks(&self) -> bool {
        false
    }

    fn supports_allocated_sizes(&self) -> bool {
        false
    }

    /// Destructive access is opt-in. Platforms without descriptor-based guards
    /// keep the default implementation disabled.
    fn delete(
        &self,
        _target: &DeleteTarget,
        _cancel: &AtomicBool,
        _progress: &mut dyn FnMut(DeleteProgress),
    ) -> io::Result<DeleteProgress> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "safe deletion is unavailable on this platform",
        ))
    }
}

pub const fn supports_safe_deletion() -> bool {
    cfg!(target_os = "linux")
}

pub(crate) fn validate_relative(path: &Path) -> io::Result<()> {
    if path
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
    {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid relative path",
        ))
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn protected_system_path(path: &Path) -> bool {
    path.parent().is_none()
        || path == Path::new("/storage")
        || [
            "/proc", "/sys", "/dev", "/boot", "/etc", "/usr", "/flash", "/run", "/var", "/root",
            "/bin", "/sbin", "/lib", "/lib64",
        ]
        .iter()
        .any(|p| path.starts_with(p))
}

/// Resolve only the explicitly supplied root. Filesystem roots are never accepted.
pub fn open_root(path: &Path) -> io::Result<Box<dyn StorageAdapter>> {
    if !path.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "root must be absolute",
        ));
    }
    let root = path.canonicalize()?;
    if root.parent().is_none() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "filesystem root forbidden",
        ));
    }
    #[cfg(target_os = "linux")]
    {
        return Ok(Box::new(linux::LinuxStorage::open(&root)?));
    }
    #[cfg(windows)]
    {
        return Ok(Box::new(windows::WindowsStorage::open(root)?));
    }
    #[allow(unreachable_code)]
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "unsupported platform",
    ))
}
/// Discover only the configured root and the optional ROCKNIX secondary root.
/// Call on a worker because metadata access can block.
pub fn available_roots(root: &Path) -> Vec<std::path::PathBuf> {
    let mut roots = Vec::new();
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    if root == Path::new("/roms") || root == Path::new("/roms2") {
        for path in [Path::new("/roms"), Path::new("/roms2")] {
            push_distinct_root(&mut roots, path);
        }
        return roots;
    }
    push_distinct_root(&mut roots, root);
    roots
}

fn push_distinct_root(roots: &mut Vec<std::path::PathBuf>, root: &Path) {
    if !root.is_absolute() || !root.is_dir() {
        return;
    }
    let Ok(real) = root.canonicalize() else {
        return;
    };
    for previous in roots.iter() {
        if previous.canonicalize().is_ok_and(|p| p == real) {
            return;
        }
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::MetadataExt;
            if let (Ok(a), Ok(b)) = (std::fs::metadata(previous), std::fs::metadata(&real))
                && a.ino() != 0
                && a.dev() == b.dev()
                && a.ino() == b.ino()
            {
                return;
            }
        }
    }
    roots.push(root.to_owned());
}

/// Query capacity only on a worker. Values are total and free bytes on the volume.
#[cfg(windows)]
pub fn volume_capacity(root: &Path) -> Option<(u64, u64)> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let path: Vec<u16> = root.as_os_str().encode_wide().chain(Some(0)).collect();
    let (mut available, mut total, mut free) = (0, 0, 0);
    // The path is NUL terminated and the three output pointers are valid.
    let ok = unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut available, &mut total, &mut free) };
    (ok != 0).then_some((total, free))
}
#[cfg(target_os = "linux")]
pub fn volume_capacity(root: &Path) -> Option<(u64, u64)> {
    let s = rustix::fs::statvfs(root).ok()?;
    Some((
        s.f_blocks.saturating_mul(s.f_frsize),
        s.f_bfree.saturating_mul(s.f_frsize),
    ))
}
#[cfg(not(any(windows, target_os = "linux")))]
pub fn volume_capacity(_: &Path) -> Option<(u64, u64)> {
    None
}

#[cfg(test)]
mod root_tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn protects_system_paths() {
        for path in ["/", "/usr/bin", "/flash", "/dev/mmcblk0", "/storage"] {
            assert!(protected_system_path(Path::new(path)));
        }
        assert!(!protected_system_path(Path::new(
            "/storage/.config/retrotree/cache"
        )));
        assert!(!protected_system_path(Path::new("/storage/roms")));
    }

    #[test]
    fn equivalent_roots_are_not_listed_twice() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let fixture =
            std::env::temp_dir().join(format!("retrotree-roots-{}-{nonce}", std::process::id()));
        std::fs::create_dir(&fixture).unwrap();
        let first = fixture.join("first");
        let second = fixture.join("second");
        std::fs::create_dir(&first).unwrap();
        std::fs::create_dir(&second).unwrap();
        let mut roots = Vec::new();
        push_distinct_root(&mut roots, &first);
        push_distinct_root(&mut roots, &first);
        #[cfg(target_os = "linux")]
        {
            let alias = fixture.join("alias");
            std::os::unix::fs::symlink(&first, &alias).unwrap();
            push_distinct_root(&mut roots, &alias);
        }
        push_distinct_root(&mut roots, &second);
        assert_eq!(roots, vec![first, second]);
        std::fs::remove_dir_all(fixture).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn destructive_operations_are_disabled_on_windows() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("retrotree-readonly-{nonce}"));
        std::fs::create_dir(&root).unwrap();
        let adapter = open_root(&root).unwrap();
        let target = DeleteTarget {
            path: "file.rom".into(),
            kind: EntryKind::File,
            identity: None,
            modified_ns: None,
        };
        assert!(!supports_safe_deletion());
        assert_eq!(
            adapter
                .delete(&target, &AtomicBool::new(false), &mut |_| {})
                .unwrap_err()
                .kind(),
            io::ErrorKind::Unsupported
        );
        std::fs::remove_dir(root).unwrap();
    }
}
