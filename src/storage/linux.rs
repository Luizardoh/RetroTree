use super::{
    DeleteProgress, DeleteTarget, DirectoryReader, Entry, EntryKind, FileIdentity, StorageAdapter,
    mounts, validate_relative,
};
use rustix::fd::{AsFd, BorrowedFd, OwnedFd};
use rustix::fs::{
    AtFlags, Dir, FileType, Mode, OFlags, ResolveFlags, StatxFlags, fstat, fstatfs, open, openat,
    openat2, statat, statx, unlinkat,
};
use std::collections::HashSet;
use std::ffi::CString;
use std::ffi::OsString;
use std::io;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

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
    identity_context: super::IdentityContext,
}

impl LinuxStorage {
    pub(super) fn open(path: &Path) -> io::Result<Self> {
        if super::protected_system_path(path) || path.starts_with("/storage/.config") {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "system root forbidden",
            ));
        }
        let mountinfo = std::fs::read("/proc/self/mountinfo")?;
        let mounts = mounts::mount_paths(&mountinfo)?;
        let root = open(path, DIRECTORY, Mode::empty())?;
        let device = fstat(&root)?.st_dev;
        let filesystem_magic = fstatfs(&root)?.f_type as u64;
        let mount_id = statx(&root, ".", AtFlags::empty(), StatxFlags::MNT_ID)
            .ok()
            .filter(|stat| stat.stx_mask & StatxFlags::MNT_ID.bits() != 0)
            .map(|stat| stat.stx_mnt_id)
            .or(mounts::mount_id_for_path(&mountinfo, path)?);
        let namespace = std::fs::metadata("/proc/self/ns/mnt").ok();
        let boot_id = std::fs::read_to_string("/proc/sys/kernel/random/boot_id")
            .ok()
            .map(|id| id.trim().to_owned())
            .filter(|id| !id.is_empty());
        let mount_session =
            mount_id
                .zip(namespace)
                .zip(boot_id)
                .map(|((mount_id, namespace), boot_id)| {
                    use std::os::unix::fs::MetadataExt;
                    super::MountSessionToken {
                        process_epoch: process_epoch(),
                        boot_id,
                        mount_namespace_device: namespace.dev(),
                        mount_namespace_inode: namespace.ino(),
                        mount_id,
                        device,
                    }
                });
        // exFAT and FAT/VFAT expose directory identities that are not treated
        // as stable across mount sessions. Other Linux filesystems are only
        // trusted within the current mount session, never across a cache load.
        let reliability = if matches!(filesystem_magic, 0x2011_bab0 | 0x0000_4d44) {
            super::IdentityReliability::VolatileAcrossMounts
        } else if mount_session.is_some() {
            super::IdentityReliability::MountSession
        } else {
            super::IdentityReliability::Unknown
        };
        Ok(Self {
            root,
            path: path.to_owned(),
            device,
            mounts: Arc::new(mounts),
            identity_context: super::IdentityContext {
                reliability,
                mount_session,
            },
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

    fn delete_entry(
        &self,
        parent: BorrowedFd<'_>,
        name: &std::ffi::CStr,
        absolute: &Path,
        expected: Option<&DeleteTarget>,
        cancel: &std::sync::atomic::AtomicBool,
        progress: &mut dyn FnMut(DeleteProgress),
    ) -> io::Result<DeleteProgress> {
        if cancel.load(std::sync::atomic::Ordering::Acquire) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
        }
        if self.mounts.contains(absolute) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "mount boundary",
            ));
        }
        let before = statat(parent, name, AtFlags::SYMLINK_NOFOLLOW)?;
        if before.st_dev != self.device {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "volume boundary",
            ));
        }
        let file_type = FileType::from_raw_mode(before.st_mode);
        let kind = match file_type {
            FileType::Directory => EntryKind::Directory,
            FileType::RegularFile => EntryKind::File,
            FileType::Symlink => EntryKind::Link,
            _ => EntryKind::Special,
        };
        if kind == EntryKind::Link || kind == EntryKind::Special {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "link or special file",
            ));
        }
        if let Some(target) = expected
            && (target.kind != kind
                || target.identity.is_some_and(|identity| {
                    identity
                        != FileIdentity {
                            volume: before.st_dev,
                            file: before.st_ino,
                        }
                })
                || target
                    .modified_ns
                    .is_some_and(|time| time != modified_ns(&before)))
        {
            return Err(io::Error::other("target changed since index observation"));
        }
        if kind == EntryKind::File {
            let current = statat(parent, name, AtFlags::SYMLINK_NOFOLLOW)?;
            if current.st_dev != before.st_dev
                || current.st_ino != before.st_ino
                || current.st_mode != before.st_mode
            {
                return Err(io::Error::other("file identity changed during deletion"));
            }
            unlinkat(parent, name, AtFlags::empty())?;
            let result = DeleteProgress {
                files: 1,
                logical_bytes: u128::try_from(before.st_size).unwrap_or(0),
                allocated_bytes: u128::try_from(before.st_blocks)
                    .ok()
                    .map(|blocks| blocks * 512),
                ..DeleteProgress::default()
            };
            progress(result);
            return Ok(result);
        }

        let child_fd = openat2(
            parent,
            name,
            DIRECTORY,
            Mode::empty(),
            ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_XDEV,
        )?;
        let opened = fstat(&child_fd)?;
        if opened.st_dev != before.st_dev
            || opened.st_ino != before.st_ino
            || opened.st_dev != self.device
        {
            return Err(io::Error::other("directory identity changed"));
        }
        let mut dir = Dir::new(child_fd)?;
        let mut total = DeleteProgress {
            allocated_bytes: Some(0),
            ..DeleteProgress::default()
        };
        while let Some(entry) = dir.read() {
            let entry = entry?;
            let child = entry.file_name();
            if child.to_bytes() == b"." || child.to_bytes() == b".." {
                continue;
            }
            let child_os = OsString::from_vec(child.to_bytes().to_vec());
            let child_path = absolute.join(&child_os);
            let removed =
                self.delete_entry(dir.fd()?, child, &child_path, None, cancel, progress)?;
            total.files += removed.files;
            total.directories += removed.directories;
            total.logical_bytes = total.logical_bytes.saturating_add(removed.logical_bytes);
            total.allocated_bytes = total
                .allocated_bytes
                .zip(removed.allocated_bytes)
                .map(|(a, b)| a.saturating_add(b));
        }
        let current = statat(parent, name, AtFlags::SYMLINK_NOFOLLOW)?;
        if current.st_dev != before.st_dev
            || current.st_ino != before.st_ino
            || FileType::from_raw_mode(current.st_mode) != FileType::Directory
        {
            return Err(io::Error::other(
                "directory identity changed during deletion",
            ));
        }
        if cancel.load(std::sync::atomic::Ordering::Acquire) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
        }
        unlinkat(parent, name, AtFlags::REMOVEDIR)?;
        total.directories += 1;
        progress(DeleteProgress {
            directories: 1,
            allocated_bytes: Some(0),
            ..DeleteProgress::default()
        });
        Ok(total)
    }
}

impl StorageAdapter for LinuxStorage {
    fn identity_context(&self) -> super::IdentityContext {
        self.identity_context.clone()
    }

    fn delete(
        &self,
        target: &DeleteTarget,
        cancel: &std::sync::atomic::AtomicBool,
        progress: &mut dyn FnMut(DeleteProgress),
    ) -> io::Result<DeleteProgress> {
        validate_relative(&target.path)?;
        if target.path.as_os_str().is_empty() || target.kind == EntryKind::Boundary {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "protected root",
            ));
        }
        let parent_path = target.path.parent().unwrap_or_else(|| Path::new(""));
        let (parent, absolute_parent) = self.directory_fd(parent_path)?;
        let name = target
            .path
            .file_name()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid target"))?;
        let c_name = CString::new(name.as_bytes())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "NUL in target"))?;
        self.delete_entry(
            parent.as_fd(),
            c_name.as_c_str(),
            &absolute_parent.join(name),
            Some(target),
            cancel,
            progress,
        )
    }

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

fn process_epoch() -> u128 {
    static EPOCH: OnceLock<u128> = OnceLock::new();
    *EPOCH.get_or_init(|| {
        let time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        (time << 32) ^ u128::from(std::process::id())
    })
}

fn modified_ns(stat: &rustix::fs::Stat) -> u64 {
    u64::try_from(stat.st_mtime)
        .ok()
        .and_then(|s| s.checked_mul(1_000_000_000))
        .and_then(|s| s.checked_add(widen_unsigned(stat.st_mtime_nsec)))
        .unwrap_or(0)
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;
    use std::sync::atomic::AtomicBool;

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "retrotree-delete-test-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn target(root: &Path, path: &Path, kind: EntryKind) -> DeleteTarget {
        let metadata = std::fs::symlink_metadata(root.join(path)).unwrap();
        DeleteTarget {
            path: path.to_owned(),
            kind,
            identity: Some(FileIdentity {
                volume: metadata.dev(),
                file: metadata.ino(),
            }),
            modified_ns: Some(
                metadata.mtime() as u64 * 1_000_000_000 + metadata.mtime_nsec() as u64,
            ),
        }
    }

    #[test]
    fn removes_file_and_nested_directory_without_following_links() {
        let fixture = Fixture::new();
        let root = fixture.0.join("roms");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("one.rom"), b"one").unwrap();
        std::fs::create_dir_all(root.join("nested")).unwrap();
        std::fs::write(root.join("nested/two.rom"), b"two-two").unwrap();
        let storage = LinuxStorage::open(&root).unwrap();
        let file = target(&root, Path::new("one.rom"), EntryKind::File);
        let directory = target(&root, Path::new("nested"), EntryKind::Directory);
        let cancel = AtomicBool::new(false);
        let mut updates = Vec::new();
        storage
            .delete(&file, &cancel, &mut |update| updates.push(update))
            .unwrap();
        let report = storage
            .delete(&directory, &cancel, &mut |update| updates.push(update))
            .unwrap();
        assert!(!root.join("one.rom").exists());
        assert!(!root.join("nested").exists());
        assert_eq!(report.files, 1);
        assert_eq!(report.logical_bytes, 7);
    }

    #[test]
    fn refuses_symlinks_and_changed_identity() {
        let fixture = Fixture::new();
        let root = fixture.0.join("roms");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("outside.rom"), b"preserve").unwrap();
        std::fs::write(root.join("victim.rom"), b"old").unwrap();
        std::os::unix::fs::symlink(root.join("outside.rom"), root.join("link.rom")).unwrap();
        let storage = LinuxStorage::open(&root).unwrap();
        let link = DeleteTarget {
            path: PathBuf::from("link.rom"),
            kind: EntryKind::Link,
            identity: None,
            modified_ns: None,
        };
        let cancel = AtomicBool::new(false);
        assert!(storage.delete(&link, &cancel, &mut |_| {}).is_err());
        let stale = target(&root, Path::new("victim.rom"), EntryKind::File);
        std::fs::remove_file(root.join("victim.rom")).unwrap();
        std::fs::write(root.join("victim.rom"), b"new content").unwrap();
        assert!(storage.delete(&stale, &cancel, &mut |_| {}).is_err());
        assert_eq!(
            std::fs::read(root.join("outside.rom")).unwrap(),
            b"preserve"
        );
        assert!(root.join("link.rom").symlink_metadata().is_ok());
    }

    #[test]
    fn cancellation_leaves_target_present() {
        let fixture = Fixture::new();
        let root = fixture.0.join("roms");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("keep.rom"), b"keep").unwrap();
        let storage = LinuxStorage::open(&root).unwrap();
        let item = target(&root, Path::new("keep.rom"), EntryKind::File);
        let cancel = AtomicBool::new(true);
        assert_eq!(
            storage
                .delete(&item, &cancel, &mut |_| {})
                .unwrap_err()
                .kind(),
            io::ErrorKind::Interrupted
        );
        assert!(root.join("keep.rom").exists());
    }

    #[test]
    fn selected_multiple_files_can_be_removed_sequentially() {
        let fixture = Fixture::new();
        let root = fixture.0.join("roms");
        std::fs::create_dir(&root).unwrap();
        for name in ["a.rom", "b.rom"] {
            std::fs::write(root.join(name), b"x").unwrap();
        }
        let storage = LinuxStorage::open(&root).unwrap();
        let cancel = AtomicBool::new(false);
        for name in ["a.rom", "b.rom"] {
            let item = target(&root, Path::new(name), EntryKind::File);
            storage.delete(&item, &cancel, &mut |_| {}).unwrap();
        }
        assert!(!root.join("a.rom").exists());
        assert!(!root.join("b.rom").exists());
    }

    #[test]
    fn refuses_root_and_mount_boundary() {
        let fixture = Fixture::new();
        let root = fixture.0.join("roms");
        std::fs::create_dir_all(root.join("mounted")).unwrap();
        std::fs::write(root.join("mounted/file.rom"), b"keep").unwrap();
        let mut storage = LinuxStorage::open(&root).unwrap();
        let cancel = AtomicBool::new(false);
        let root_target = DeleteTarget {
            path: PathBuf::new(),
            kind: EntryKind::Directory,
            identity: None,
            modified_ns: None,
        };
        assert!(storage.delete(&root_target, &cancel, &mut |_| {}).is_err());
        storage.mounts = Arc::new(HashSet::from([root.join("mounted")]));
        let mounted = target(&root, Path::new("mounted"), EntryKind::Directory);
        assert!(storage.delete(&mounted, &cancel, &mut |_| {}).is_err());
        assert!(root.join("mounted/file.rom").exists());
    }

    #[test]
    fn cancellation_during_tree_walk_reports_partial_removal() {
        let fixture = Fixture::new();
        let root = fixture.0.join("roms");
        std::fs::create_dir_all(root.join("folder")).unwrap();
        for n in 0..8 {
            std::fs::write(root.join("folder").join(format!("{n}.rom")), b"data").unwrap();
        }
        let storage = LinuxStorage::open(&root).unwrap();
        let folder = target(&root, Path::new("folder"), EntryKind::Directory);
        let cancel = AtomicBool::new(false);
        let mut removed_files = 0u64;
        let result = storage.delete(&folder, &cancel, &mut |delta| {
            removed_files += delta.files;
            if removed_files == 1 {
                cancel.store(true, std::sync::atomic::Ordering::Release);
            }
        });
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Interrupted);
        assert!(root.join("folder").is_dir());
        assert_eq!(std::fs::read_dir(root.join("folder")).unwrap().count(), 7);
    }

    #[test]
    fn permission_denial_preserves_the_target_when_enforced_by_the_os() {
        use std::os::unix::fs::PermissionsExt;

        let fixture = Fixture::new();
        let root = fixture.0.join("roms");
        std::fs::create_dir_all(root.join("locked")).unwrap();
        std::fs::write(root.join("locked/item.rom"), b"keep").unwrap();
        let storage = LinuxStorage::open(&root).unwrap();
        let item = target(&root, Path::new("locked/item.rom"), EntryKind::File);
        let cancel = AtomicBool::new(false);
        let permissions = std::fs::Permissions::from_mode(0o555);
        std::fs::set_permissions(root.join("locked"), permissions).unwrap();
        let result = storage.delete(&item, &cancel, &mut |_| {});
        std::fs::set_permissions(root.join("locked"), std::fs::Permissions::from_mode(0o755))
            .unwrap();
        if let Err(error) = result {
            assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
            assert!(root.join("locked/item.rom").exists());
        } else {
            // Privileged test runners may bypass directory write permissions.
            assert!(!root.join("locked/item.rom").exists());
        }
    }
}
