use std::collections::HashSet;
use std::io;
use std::path::PathBuf;

/// Decode the octal escapes used in Linux mountinfo field 5.
pub(super) fn mount_paths(data: &[u8]) -> io::Result<HashSet<PathBuf>> {
    let mut paths = HashSet::new();
    for line in data.split(|&b| b == b'\n').filter(|line| !line.is_empty()) {
        let field = line.split(|&b| b == b' ').nth(4).ok_or_else(invalid)?;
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
        let path = {
            use std::os::unix::ffi::OsStringExt;
            PathBuf::from(std::ffi::OsString::from_vec(decoded))
        };
        #[cfg(not(target_os = "linux"))]
        let path = PathBuf::from(String::from_utf8(decoded).map_err(|_| invalid())?);
        paths.insert(path);
    }
    if paths.is_empty() {
        return Err(invalid());
    }
    Ok(paths)
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid mountinfo")
}

#[cfg(test)]
mod tests {
    use super::mount_paths;
    use std::path::Path;

    #[test]
    fn decodes_mount_escapes() {
        let paths = mount_paths(b"1 2 3:4 / /media/a\\040b rw - ext4 x rw\n").unwrap();
        assert!(paths.contains(Path::new("/media/a b")));
        assert!(mount_paths(b"bad").is_err());
        assert!(mount_paths(b"1 2 3 / /bad\\09x rw").is_err());
    }
}
