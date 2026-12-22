use super::{DirectoryReader, Entry, EntryKind, StorageAdapter, validate_relative};
use std::fs::{self, ReadDir};
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const REPARSE_POINT: u32 = 0x400;

pub(super) struct WindowsStorage {
    root: PathBuf,
}

impl WindowsStorage {
    pub(super) fn open(root: PathBuf) -> io::Result<Self> {
        let metadata = fs::symlink_metadata(&root)?;
        if !metadata.is_dir() || metadata.file_attributes() & REPARSE_POINT != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "invalid root",
            ));
        }
        Ok(Self { root })
    }

    fn validated_path(&self, relative: &Path) -> io::Result<PathBuf> {
        validate_relative(relative)?;
        let mut path = self.root.clone();
        for part in relative.components() {
            path.push(part);
            let metadata = fs::symlink_metadata(&path)?;
            if !metadata.is_dir() || metadata.file_attributes() & REPARSE_POINT != 0 {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "reparse point or non-directory",
                ));
            }
        }
        if !path.canonicalize()?.starts_with(&self.root) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "root changed",
            ));
        }
        Ok(path)
    }
}

impl StorageAdapter for WindowsStorage {
    fn open_directory(&self, relative: &Path) -> io::Result<Box<dyn DirectoryReader>> {
        let path = self.validated_path(relative)?;
        Ok(Box::new(WindowsDirectory(fs::read_dir(path)?)))
    }

    fn directory_stamp(&self, relative: &Path) -> io::Result<Option<u128>> {
        let metadata = fs::symlink_metadata(self.validated_path(relative)?)?;
        Ok(metadata
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos()))
    }
}

struct WindowsDirectory(ReadDir);

impl DirectoryReader for WindowsDirectory {
    fn next_entry(&mut self) -> io::Result<Option<Entry>> {
        let Some(entry) = self.0.next() else {
            return Ok(None);
        };
        let entry = entry?;
        let name = entry.file_name();
        let Ok(metadata) = fs::symlink_metadata(entry.path()) else {
            return Ok(Some(Entry::unknown(name)));
        };
        let kind = if metadata.file_attributes() & REPARSE_POINT != 0 {
            EntryKind::Link
        } else if metadata.is_dir() {
            EntryKind::Directory
        } else if metadata.is_file() {
            EntryKind::File
        } else {
            EntryKind::Special
        };
        Ok(Some(Entry {
            name,
            kind,
            logical: (kind == EntryKind::File).then_some(metadata.len()),
            allocated: None,
            identity: None,
            links: None,
            modified_ns: metadata
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .and_then(|d| u64::try_from(d.as_nanos()).ok()),
        }))
    }
}
