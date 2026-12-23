//! Read-only platform boundary. Paths passed to readers are relative to an explicit root.
use std::ffi::OsString;
use std::io;
use std::path::{Component, Path};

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
    if root.is_absolute() && root.is_dir() {
        roots.push(root.to_owned());
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    if root == Path::new("/roms") || root == Path::new("/roms2") {
        roots.clear();
        for path in [Path::new("/roms"), Path::new("/roms2")] {
            if path.is_dir() {
                roots.push(path.to_owned());
            }
        }
    }
    roots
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
