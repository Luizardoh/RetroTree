use super::{Scope, codec};
use crate::filesystem::index::{Index, NodeId};
use crate::storage::FileIdentity;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

const MAGIC: &[u8; 8] = b"RTCPORT1";
const VERSION: u32 = 1;

fn invalid_segment() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid Ports segment")
}

pub(super) fn trace(path: &Path, event: &str) {
    if std::env::var_os("RETROTREE_PORTS_TRACE").is_some() {
        eprintln!(
            "RETROTREE_PORTS_TRACE path={} event={event}",
            path.display()
        );
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct IdentityStamp {
    pub identity: Option<FileIdentity>,
    pub modified_ns: Option<u64>,
    pub generation: u64,
}

pub(crate) fn next_generation() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
        .min(u128::from(u64::MAX)) as u64
}

pub(crate) fn is_installation_path(path: &Path) -> bool {
    let mut components = path.components();
    matches!(components.next(), Some(std::path::Component::Normal(name)) if name.to_string_lossy().eq_ignore_ascii_case("ports"))
        && matches!(components.next(), Some(std::path::Component::Normal(_)))
        && components.next().is_none()
}

pub(crate) fn installation_root(path: &Path) -> Option<PathBuf> {
    let mut components = path.components();
    let ports = match components.next()? {
        std::path::Component::Normal(name)
            if name.to_string_lossy().eq_ignore_ascii_case("ports") =>
        {
            name.to_owned()
        }
        _ => return None,
    };
    let install = match components.next()? {
        std::path::Component::Normal(name) => name.to_owned(),
        _ => return None,
    };
    Some(PathBuf::from(ports).join(install))
}

pub(crate) fn installation_paths(index: &Index) -> Vec<PathBuf> {
    let mut result = Vec::new();
    let Some(ports_id) = index.find(Path::new("ports")) else {
        // On case-insensitive filesystems the spelling in the index may differ.
        let Some(ports_id) = (1..index.nodes().len() as NodeId).find(|&id| {
            index.nodes()[id as usize].parent == 0
                && index.nodes()[id as usize]
                    .name
                    .to_string_lossy()
                    .eq_ignore_ascii_case("ports")
        }) else {
            return result;
        };
        collect_installations(index, ports_id, &mut result);
        return result;
    };
    collect_installations(index, ports_id, &mut result);
    result
}

fn collect_installations(index: &Index, ports_id: NodeId, output: &mut Vec<PathBuf>) {
    let mut child = index.nodes()[ports_id as usize].first_child;
    while child != u32::MAX {
        if index.nodes()[child as usize].kind == crate::storage::EntryKind::Directory
            && let Some(path) = index.relative_path(child)
        {
            output.push(path);
        }
        child = index.nodes()[child as usize].next_sibling;
    }
}

pub(crate) fn cache_directory(base: &Path) -> PathBuf {
    base.join("ports")
}

fn segment_path(base: &Path, scope: &Scope, path: &Path) -> io::Result<PathBuf> {
    let mut key = Vec::new();
    codec::put_scope(&mut key, scope)?;
    codec::put_path(&mut key, path)?;
    Ok(cache_directory(base).join(format!("p-{:016x}.rtc", codec::checksum(&key))))
}

pub(crate) fn save_segment(
    base: &Path,
    scope: &Scope,
    path: &Path,
    index: &Index,
    root: NodeId,
    stamp: IdentityStamp,
    cancel: &AtomicBool,
) -> io::Result<u64> {
    let directory = cache_directory(base);
    fs::create_dir_all(&directory)?;
    let canonical_base = base.canonicalize()?;
    let metadata = fs::symlink_metadata(&directory)?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(io::Error::other(
            "directorio de caché secundaria no autorizado",
        ));
    }
    let directory = directory.canonicalize()?;
    if !directory.starts_with(&canonical_base) {
        return Err(io::Error::other(
            "caché secundaria fuera del directorio autorizado",
        ));
    }
    let path_on_disk = segment_path(base, scope, path)?;
    let mut data = vec![0];
    codec::put_scope(&mut data, scope)?;
    codec::put_path(&mut data, path)?;
    codec::put_u64(&mut data, u64::from(stamp.identity.is_some()));
    if let Some(identity) = stamp.identity {
        codec::put_u64(&mut data, identity.volume);
        codec::put_u64(&mut data, identity.file);
    }
    codec::put_u64(&mut data, stamp.modified_ns.unwrap_or(u64::MAX));
    codec::put_u64(&mut data, stamp.generation);
    codec::put_tree(&mut data, index, root, cancel)?;
    let (_, free) = crate::storage::volume_capacity(&directory)
        .ok_or_else(|| io::Error::other("no se pudo comprobar el espacio libre de Ports"))?;
    if free < data.len() as u64 + 32 {
        return Err(io::Error::other(
            "espacio insuficiente para la caché detallada de Ports",
        ));
    }
    super::save_atomic(&path_on_disk, MAGIC, VERSION, &data, cancel)
}

pub(crate) fn load_segment(
    base: &Path,
    scope: &Scope,
    path: &Path,
    expected: IdentityStamp,
    allow_historical_volatile_identity: bool,
    cancel: &AtomicBool,
) -> io::Result<Option<Index>> {
    let directory = cache_directory(base);
    let directory_metadata = match fs::symlink_metadata(&directory) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            trace(path, "segment_directory_missing");
            return Ok(None);
        }
        Err(error) => return Err(error),
    };
    if directory_metadata.file_type().is_symlink() || !directory_metadata.is_dir() {
        return Err(io::Error::other(
            "directorio de caché detallada de Ports no autorizado",
        ));
    }
    let canonical_base = base.canonicalize()?;
    if !directory.canonicalize()?.starts_with(&canonical_base) {
        return Err(io::Error::other(
            "caché detallada de Ports fuera del directorio autorizado",
        ));
    }
    let path_on_disk = segment_path(base, scope, path)?;
    let metadata = match fs::symlink_metadata(&path_on_disk) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            trace(path, "segment_missing");
            return Ok(None);
        }
        Err(error) => return Err(error),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(io::Error::other(
            "caché detallada de Ports no es un archivo regular",
        ));
    }
    if metadata.len() > super::MAX_DISK {
        return Err(io::Error::other(
            "caché detallada de Ports excede su límite",
        ));
    }
    let mut file = std::io::BufReader::new(File::open(&path_on_disk)?);
    let mut magic = [0; 8];
    let mut version = [0; 4];
    for (buffer, part) in [(&mut magic[..], "magic"), (&mut version[..], "version")] {
        if let Err(error) = file.read_exact(buffer) {
            if matches!(
                error.kind(),
                io::ErrorKind::UnexpectedEof | io::ErrorKind::InvalidData
            ) {
                trace(path, &format!("invalid_segment_header part={part}"));
                return Ok(None);
            }
            return Err(error);
        }
    }
    if &magic != MAGIC || u32::from_le_bytes(version) != VERSION {
        trace(path, "unsupported_segment_format");
        return Ok(None);
    }
    let available = metadata.len().saturating_sub(12);
    let decoded = codec::read_frame(&mut file, available, cancel, |decoder| {
        if decoder.byte()? != 0 {
            return Err(invalid_segment());
        }
        let stored_scope = codec::get_scope(decoder)?;
        let stored_path = codec::get_path(decoder)?;
        let identity = match decoder.u64()? {
            0 => None,
            1 => Some(FileIdentity {
                volume: decoder.u64()?,
                file: decoder.u64()?,
            }),
            _ => return Err(invalid_segment()),
        };
        let modified = match decoder.u64()? {
            u64::MAX => None,
            value => Some(value),
        };
        let generation = decoder.u64()?;
        let index = codec::get_tree(decoder, cancel)?;
        Ok((
            stored_scope,
            stored_path,
            IdentityStamp {
                identity,
                modified_ns: modified,
                generation,
            },
            index,
        ))
    });
    let Some(((stored_scope, stored_path, stored, index), frame_bytes)) = (match decoded {
        Ok(frame) => frame,
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::UnexpectedEof | io::ErrorKind::InvalidData
            ) =>
        {
            trace(path, "corrupt_segment_payload");
            return Ok(None);
        }
        Err(error) => return Err(error),
    }) else {
        trace(path, "incomplete_segment_frame");
        return Ok(None);
    };
    let identity_matches = stored.identity == expected.identity
        || (allow_historical_volatile_identity
            && stored
                .identity
                .zip(expected.identity)
                .is_some_and(|(stored, current)| stored.volume == current.volume));
    if frame_bytes + 12 != metadata.len()
        || stored_scope != *scope
        || stored_path != path
        || !identity_matches
        || stored.modified_ns != expected.modified_ns
        || stored.generation != expected.generation
    {
        trace(path, "segment_identity_or_generation_mismatch");
        return Ok(None);
    }
    let mut index = index;
    index.replace_root_identity(expected.identity);
    trace(path, "segment_loaded");
    Ok(Some(index))
}

pub(crate) fn remove_valid_segments_except(
    base: &Path,
    scope: &Scope,
    keep: &HashSet<PathBuf>,
) -> io::Result<usize> {
    let directory = cache_directory(base);
    let metadata = match fs::symlink_metadata(&directory) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error),
    };
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(io::Error::other(
            "directorio de caché secundaria no autorizado",
        ));
    }
    let mut removed = 0;
    for entry in fs::read_dir(&directory)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !name.starts_with("p-") || !name.ends_with(".rtc") {
            continue;
        }
        let file_metadata = fs::symlink_metadata(entry.path())?;
        if file_metadata.file_type().is_symlink() || !file_metadata.is_file() {
            continue;
        }
        let segment_path = entry.path();
        let mut file = std::io::BufReader::new(File::open(&segment_path)?);
        let mut magic = [0; 8];
        let mut version = [0; 4];
        if file.read_exact(&mut magic).is_err()
            || file.read_exact(&mut version).is_err()
            || &magic != MAGIC
            || u32::from_le_bytes(version) != VERSION
        {
            continue;
        }
        let cancel = AtomicBool::new(false);
        let valid = codec::read_frame(
            &mut file,
            file_metadata.len().saturating_sub(12),
            &cancel,
            |d| {
                if d.byte()? != 0 {
                    return Err(io::Error::other("invalid marker"));
                }
                let stored_scope = codec::get_scope(d)?;
                let stored_path = codec::get_path(d)?;
                let valid = stored_scope == *scope && is_installation_path(&stored_path);
                Ok((stored_path, valid))
            },
        );
        let Ok(Some(((path, true), bytes))) = valid else {
            continue;
        };
        if bytes + 12 != file_metadata.len() || keep.contains(&path) {
            continue;
        }
        fs::remove_file(segment_path)?;
        removed += 1;
    }
    Ok(removed)
}
