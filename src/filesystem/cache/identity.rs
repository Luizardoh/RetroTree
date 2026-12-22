use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scope {
    pub volume: Vec<u8>,
    pub root_id: u64,
    pub logical_root: PathBuf,
    pub real_root: PathBuf,
}

pub fn identify(root: &Path) -> io::Result<Scope> {
    if !root.is_absolute() {
        return Err(io::Error::other("root must be absolute"));
    }
    let real_root = root.canonicalize()?;
    if real_root.parent().is_none() || !real_root.is_dir() {
        return Err(io::Error::other("invalid scan root"));
    }
    Ok(Scope {
        volume: volume_id(&real_root)?,
        root_id: root_id(&real_root)?,
        logical_root: root.to_owned(),
        real_root,
    })
}

#[cfg(windows)]
fn root_id(root: &Path) -> io::Result<u64> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        GetFileInformationByHandle,
    };
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(root)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // The handle is owned by `file` and info points to a correctly sized output structure.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let id = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    if id == 0 {
        return Err(io::Error::other("root file identity unavailable"));
    }
    Ok(id)
}
#[cfg(target_os = "linux")]
fn root_id(root: &Path) -> io::Result<u64> {
    use std::os::unix::fs::MetadataExt;
    Ok(std::fs::metadata(root)?.ino())
}
#[cfg(not(any(windows, target_os = "linux")))]
fn root_id(_: &Path) -> io::Result<u64> {
    Err(io::Error::other("root identity unavailable"))
}

#[cfg(windows)]
fn volume_id(root: &Path) -> io::Result<Vec<u8>> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        GetVolumeNameForVolumeMountPointW, GetVolumePathNameW,
    };
    let mut input: Vec<u16> = root.as_os_str().encode_wide().collect();
    input.push(0);
    let mut mount = vec![0u16; 32768];
    let mut guid = vec![0u16; 1024];
    // Windows requires NUL-terminated input and writable buffers with the
    // supplied UTF-16 lengths. Both buffers remain alive during the calls.
    let ok = unsafe { GetVolumePathNameW(input.as_ptr(), mount.as_mut_ptr(), mount.len() as u32) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    // The first call writes a terminated mount path into `mount`.
    let ok = unsafe {
        GetVolumeNameForVolumeMountPointW(mount.as_ptr(), guid.as_mut_ptr(), guid.len() as u32)
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let end = guid
        .iter()
        .position(|&c| c == 0)
        .ok_or_else(|| io::Error::other("invalid volume GUID"))?;
    if end == 0 {
        return Err(io::Error::other("empty volume GUID"));
    }
    let mut id = b"windows-guid:".to_vec();
    for unit in &guid[..end] {
        id.extend_from_slice(&unit.to_le_bytes());
    }
    Ok(id)
}

#[cfg(target_os = "linux")]
fn volume_id(root: &Path) -> io::Result<Vec<u8>> {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    let device = std::fs::metadata(root)?.dev();
    let mut matches = Vec::new();
    for entry in std::fs::read_dir("/dev/disk/by-uuid")? {
        let entry = entry?;
        if let Ok(meta) = std::fs::metadata(entry.path())
            && meta.file_type().is_block_device()
            && meta.rdev() == device
        {
            use std::os::unix::ffi::OsStrExt;
            matches.push(entry.file_name().as_bytes().to_vec());
        }
    }
    if matches.len() != 1 {
        return Err(io::Error::other("volume UUID unavailable or ambiguous"));
    }
    let mut id = b"linux-uuid:".to_vec();
    id.extend_from_slice(&matches[0]);
    Ok(id)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn volume_id(_: &Path) -> io::Result<Vec<u8>> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "volume identity unavailable",
    ))
}

#[cfg(windows)]
pub(super) fn native(value: &std::ffi::OsStr) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt;
    value.encode_wide().flat_map(u16::to_le_bytes).collect()
}
#[cfg(windows)]
pub(super) fn from_native(bytes: &[u8]) -> io::Result<std::ffi::OsString> {
    use std::os::windows::ffi::OsStringExt;
    if !bytes.len().is_multiple_of(2) {
        return Err(io::Error::other("invalid UTF-16 bytes"));
    }
    Ok(std::ffi::OsString::from_wide(
        &bytes
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect::<Vec<_>>(),
    ))
}
#[cfg(unix)]
pub(super) fn native(value: &std::ffi::OsStr) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    value.as_bytes().to_vec()
}
#[cfg(unix)]
pub(super) fn from_native(bytes: &[u8]) -> io::Result<std::ffi::OsString> {
    use std::os::unix::ffi::OsStringExt;
    Ok(std::ffi::OsString::from_vec(bytes.to_vec()))
}
