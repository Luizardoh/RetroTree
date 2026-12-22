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
