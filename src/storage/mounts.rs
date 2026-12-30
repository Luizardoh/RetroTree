use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

/// Decode the octal escapes used in Linux mountinfo field 5.
pub(super) fn mount_paths(data: &[u8]) -> io::Result<HashSet<PathBuf>> {
    let mut paths = HashSet::new();
    for line in data.split(|&b| b == b'\n').filter(|line| !line.is_empty()) {
        let field = line.split(|&b| b == b' ').nth(4).ok_or_else(invalid)?;
        paths.insert(decode_mount_path(field)?);
    }
    if paths.is_empty() {
        return Err(invalid());
    }
    Ok(paths)
}

/// Fallback for kernels or sandboxes where STATX_MNT_ID is unavailable. The
/// longest matching mountpoint identifies the mount visible at `path` now.
/// Mount IDs may be reused after a mount disappears, so callers also bind this
/// value to boot, namespace and process epochs.
pub(super) fn mount_id_for_path(data: &[u8], path: &Path) -> io::Result<Option<u64>> {
    let mut best: Option<(usize, u64)> = None;
    for line in data.split(|&b| b == b'\n').filter(|line| !line.is_empty()) {
        let fields: Vec<_> = line.split(|&b| b == b' ').collect();
        if fields.len() < 6 {
            return Err(invalid());
        }
        let id = std::str::from_utf8(fields[0])
            .map_err(|_| invalid())?
            .parse::<u64>()
            .map_err(|_| invalid())?;
        let mount_path = decode_mount_path(fields[4])?;
        if path.starts_with(&mount_path) {
            let depth = mount_path.components().count();
            if best.is_none_or(|(best_depth, _)| depth > best_depth) {
                best = Some((depth, id));
            }
        }
    }
    Ok(best.map(|(_, id)| id))
}

fn decode_mount_path(field: &[u8]) -> io::Result<PathBuf> {
    let mut decoded = Vec::new();
    let mut i = 0;
    while i < field.len() {
        if field[i] == b'\\' {
            let digits = field.get(i + 1..i + 4).ok_or_else(invalid)?;
            if !digits.iter().all(|b| (b'0'..=b'7').contains(b)) {
                return Err(invalid());
            }
            let value = (u16::from(digits[0] - b'0') << 6)
                | (u16::from(digits[1] - b'0') << 3)
                | u16::from(digits[2] - b'0');
            decoded.push(u8::try_from(value).map_err(|_| invalid())?);
            i += 4;
        } else {
            decoded.push(field[i]);
            i += 1;
        }
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStringExt;
        Ok(PathBuf::from(std::ffi::OsString::from_vec(decoded)))
    }
    #[cfg(not(target_os = "linux"))]
    {
        Ok(PathBuf::from(
            String::from_utf8(decoded).map_err(|_| invalid())?,
        ))
    }
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid mountinfo")
}

#[cfg(test)]
mod tests {
    use super::{mount_id_for_path, mount_paths};
    use std::path::Path;

    #[test]
    fn decodes_mount_escapes() {
        let paths = mount_paths(b"1 2 3:4 / /media/a\\040b rw - ext4 x rw\n").unwrap();
        assert!(paths.contains(Path::new("/media/a b")));
        assert!(mount_paths(b"bad").is_err());
        assert!(mount_paths(b"1 2 3 / /bad\\09x rw").is_err());
    }

    #[test]
    fn mount_id_fallback_uses_the_longest_matching_mountpoint() {
        let data = b"10 1 8:1 / /media rw - ext4 /dev/sda1 rw\n11 10 8:2 / /media/roms rw - exfat /dev/sdb1 rw\n";
        assert_eq!(
            mount_id_for_path(data, Path::new("/media/roms/ports")).unwrap(),
            Some(11)
        );
        assert_eq!(
            mount_id_for_path(data, Path::new("/media/other")).unwrap(),
            Some(10)
        );
    }
}
