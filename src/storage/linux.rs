use super::{
    DirectoryReader, Entry, EntryKind, FileIdentity, StorageAdapter, mounts, validate_relative,
};
use rustix::fd::OwnedFd;
use rustix::fs::{
    AtFlags, Dir, FileType, Mode, OFlags, ResolveFlags, fstat, open, openat, openat2, statat,
};
use std::collections::HashSet;
use std::ffi::OsString;
use std::io;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const DIRECTORY: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

// Linux stat fields differ in width between architectures and backends.
fn widen_unsigned<T: Into<u64>>(value: T) -> u64 {
    value.into()
}

pub(super) struct LinuxStorage {
    root: OwnedFd,
    path: PathBuf,
    device: u64,
    mounts: Arc<HashSet<PathBuf>>,
}

impl LinuxStorage {
    pub(super) fn open(path: &Path) -> io::Result<Self> {
        if super::protected_system_path(path) || path.starts_with("/storage/.config") {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "system root forbidden",
            ));
        }
        let mounts = mounts::mount_paths(&std::fs::read("/proc/self/mountinfo")?)?;
        let root = open(path, DIRECTORY, Mode::empty())?;
        let device = fstat(&root)?.st_dev;
        Ok(Self {
            root,
            path: path.to_owned(),
            device,
            mounts: Arc::new(mounts),
        })
    }

    fn directory_fd(&self, relative: &Path) -> io::Result<(OwnedFd, PathBuf)> {
        validate_relative(relative)?;
        let mut fd = openat(&self.root, ".", DIRECTORY, Mode::empty())?;
        let mut path = self.path.clone();
        for part in relative.components() {
            path.push(part);
            if self.mounts.contains(&path) {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "mount boundary",
                ));
            }
            fd = openat2(
                &fd,
                part.as_os_str(),
                DIRECTORY,
                Mode::empty(),
                ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_XDEV,
            )?;
            if fstat(&fd)?.st_dev != self.device {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "volume changed",
                ));
            }
        }
        Ok((fd, path))
    }
}

impl StorageAdapter for LinuxStorage {
    fn supports_allocated_sizes(&self) -> bool {
        true
    }

    fn can_identify_hardlinks(&self) -> bool {
        true
    }

    fn open_directory(&self, relative: &Path) -> io::Result<Box<dyn DirectoryReader>> {
        let (fd, path) = self.directory_fd(relative)?;
        Ok(Box::new(LinuxDirectory {
            dir: Dir::new(fd)?,
            path,
            device: self.device,
            mounts: self.mounts.clone(),
        }))
    }

    fn directory_stamp(&self, relative: &Path) -> io::Result<Option<u128>> {
        use std::os::unix::fs::MetadataExt;
        let (fd, _) = self.directory_fd(relative)?;
        let metadata = std::fs::File::from(fd).metadata()?;
        Ok(Some(
            (u128::from(metadata.mtime() as u64) << 64) | u128::from(metadata.mtime_nsec() as u64),
        ))
    }
}

struct LinuxDirectory {
    dir: Dir,
    path: PathBuf,
    device: u64,
    mounts: Arc<HashSet<PathBuf>>,
}

impl DirectoryReader for LinuxDirectory {
    fn next_entry(&mut self) -> io::Result<Option<Entry>> {
        loop {
            let Some(entry) = self.dir.read() else {
                return Ok(None);
            };
            let entry = entry?;
            let name = entry.file_name();
            if name.to_bytes() == b"." || name.to_bytes() == b".." {
                continue;
            }
            let native = OsString::from_vec(name.to_bytes().to_vec());
            if self.mounts.contains(&self.path.join(&native)) {
                let mut boundary = Entry::unknown(native);
                boundary.kind = EntryKind::Boundary;
                return Ok(Some(boundary));
            }
            let stat = match statat(self.dir.fd()?, name, AtFlags::SYMLINK_NOFOLLOW) {
                Ok(stat) => stat,
                Err(_) => return Ok(Some(Entry::unknown(native))),
            };
            let kind = if stat.st_dev != self.device {
                EntryKind::Boundary
            } else {
                match FileType::from_raw_mode(stat.st_mode) {
                    FileType::Directory => EntryKind::Directory,
                    FileType::RegularFile => EntryKind::File,
                    FileType::Symlink => EntryKind::Link,
                    _ => EntryKind::Special,
                }
            };
            return Ok(Some(Entry {
                name: native,
                kind,
                logical: (kind == EntryKind::File)
                    .then(|| u64::try_from(stat.st_size).ok())
                    .flatten(),
                allocated: (kind == EntryKind::File)
                    .then(|| {
                        u64::try_from(stat.st_blocks)
                            .ok()
                            .and_then(|b| b.checked_mul(512))
                    })
                    .flatten(),
                identity: Some(FileIdentity {
                    volume: stat.st_dev,
                    file: stat.st_ino,
                }),
                links: Some(widen_unsigned(stat.st_nlink)),
                modified_ns: u64::try_from(stat.st_mtime)
                    .ok()
                    .and_then(|s| s.checked_mul(1_000_000_000))
                    .and_then(|s| s.checked_add(widen_unsigned(stat.st_mtime_nsec))),
            }));
        }
    }
}
