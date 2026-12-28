use super::identity::{self, Scope};
use crate::filesystem::index::{Index, NONE, NodeId};
use crate::storage::{Entry, EntryKind, FileIdentity};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

pub const MAX_NODES: usize = 2_000_000;
pub const MAX_FRAME: usize = 256 * 1024 * 1024;
const MAX_NAME: usize = 65536;
pub const MAGIC: &[u8; 8] = b"RTCACHE4";
pub const VERSION: u32 = 2;

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid cache data")
}
pub fn checksum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
    })
}
fn u32out(out: &mut Vec<u8>, n: u32) {
    out.extend_from_slice(&n.to_le_bytes());
}
fn u64out(out: &mut Vec<u8>, n: u64) {
    out.extend_from_slice(&n.to_le_bytes());
}
fn blob(out: &mut Vec<u8>, bytes: &[u8]) -> io::Result<()> {
    if bytes.len() > MAX_NAME {
        return Err(invalid());
    }
    u32out(out, bytes.len() as u32);
    out.extend_from_slice(bytes);
    Ok(())
}
pub fn put_message(out: &mut Vec<u8>, message: &str) -> io::Result<()> {
    blob(out, message.as_bytes())
}
pub fn get_message(d: &mut Decoder<'_>) -> io::Result<String> {
    String::from_utf8(d.blob()?).map_err(|_| invalid())
}
fn opt(out: &mut Vec<u8>, value: Option<u64>) {
    out.push(u8::from(value.is_some()));
    if let Some(n) = value {
        u64out(out, n);
    }
}
fn kind(k: EntryKind) -> u8 {
    match k {
        EntryKind::Directory => 0,
        EntryKind::File => 1,
        EntryKind::Link => 2,
        EntryKind::Special => 3,
        EntryKind::Boundary => 4,
        EntryKind::Unknown => 5,
    }
}
fn read_kind(k: u8) -> io::Result<EntryKind> {
    Ok(match k {
        0 => EntryKind::Directory,
        1 => EntryKind::File,
        2 => EntryKind::Link,
        3 => EntryKind::Special,
        4 => EntryKind::Boundary,
        5 => EntryKind::Unknown,
        _ => return Err(invalid()),
    })
}

pub struct Decoder<'a> {
    input: &'a mut dyn Read,
    remaining: u64,
    hash: u64,
    cancel: &'a AtomicBool,
}
impl Decoder<'_> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<()> {
        if self.cancel.load(Ordering::Acquire) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
        }
        if bytes.len() as u64 > self.remaining {
            return Err(invalid());
        }
        self.input.read_exact(bytes)?;
        self.remaining -= bytes.len() as u64;
        for b in bytes {
            self.hash = (self.hash ^ u64::from(*b)).wrapping_mul(0x100000001b3);
        }
        Ok(())
    }
    pub fn byte(&mut self) -> io::Result<u8> {
        let mut b = [0];
        self.read(&mut b)?;
        Ok(b[0])
    }
    pub fn u32(&mut self) -> io::Result<u32> {
        let mut b = [0; 4];
        self.read(&mut b)?;
        Ok(u32::from_le_bytes(b))
    }
    pub fn u64(&mut self) -> io::Result<u64> {
        let mut b = [0; 8];
        self.read(&mut b)?;
        Ok(u64::from_le_bytes(b))
    }
    fn blob(&mut self) -> io::Result<Vec<u8>> {
        let n = self.u32()? as usize;
        if n > MAX_NAME || n as u64 > self.remaining {
            return Err(invalid());
        }
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(n).map_err(io::Error::other)?;
        bytes.resize(n, 0);
        self.read(&mut bytes)?;
        Ok(bytes)
    }
    fn opt(&mut self) -> io::Result<Option<u64>> {
        match self.byte()? {
            0 => Ok(None),
            1 => Ok(Some(self.u64()?)),
            _ => Err(invalid()),
        }
    }
    pub fn done(&self) -> bool {
        self.remaining == 0
    }
}

pub fn put_scope(out: &mut Vec<u8>, scope: &Scope) -> io::Result<()> {
    blob(out, &scope.volume)?;
    u64out(out, scope.root_id);
    blob(out, &identity::native(scope.logical_root.as_os_str()))?;
    blob(out, &identity::native(scope.real_root.as_os_str()))
}
pub fn get_scope(d: &mut Decoder<'_>) -> io::Result<Scope> {
    Ok(Scope {
        volume: d.blob()?,
        root_id: d.u64()?,
        logical_root: PathBuf::from(identity::from_native(&d.blob()?)?),
        real_root: PathBuf::from(identity::from_native(&d.blob()?)?),
    })
}
pub fn put_path(out: &mut Vec<u8>, path: &Path) -> io::Result<()> {
    let parts: Vec<_> = path.components().collect();
    if parts.len() > 256 {
        return Err(invalid());
    }
    u32out(out, parts.len() as u32);
    for part in parts {
        if !matches!(part, std::path::Component::Normal(_)) {
            return Err(invalid());
        }
        blob(out, &identity::native(part.as_os_str()))?;
    }
    Ok(())
}
pub fn get_path(d: &mut Decoder<'_>) -> io::Result<PathBuf> {
    let n = d.u32()? as usize;
    if n > 256 {
        return Err(invalid());
    }
    let mut path = PathBuf::new();
    for _ in 0..n {
        let name = identity::from_native(&d.blob()?)?;
        let p = Path::new(&name);
        if p.components().count() != 1
            || !matches!(p.components().next(), Some(std::path::Component::Normal(_)))
        {
            return Err(invalid());
        }
        path.push(name);
    }
    Ok(path)
}

pub fn put_entry(out: &mut Vec<u8>, entry: &Entry) -> io::Result<()> {
    blob(out, &identity::native(&entry.name))?;
    out.push(kind(entry.kind));
    opt(out, entry.logical);
    opt(out, entry.allocated);
    opt(out, entry.modified_ns);
    opt(out, entry.links);
    out.push(u8::from(entry.identity.is_some()));
    if let Some(id) = entry.identity {
        u64out(out, id.volume);
        u64out(out, id.file);
    }
    Ok(())
}
pub fn get_entry(d: &mut Decoder<'_>) -> io::Result<Entry> {
    let name = identity::from_native(&d.blob()?)?;
    if name.as_encoded_bytes().contains(&0) {
        return Err(invalid());
    }
    let kind = read_kind(d.byte()?)?;
    let logical = d.opt()?;
    let allocated = d.opt()?;
    let modified_ns = d.opt()?;
    let links = d.opt()?;
    let identity = match d.byte()? {
        0 => None,
        1 => Some(FileIdentity {
            volume: d.u64()?,
            file: d.u64()?,
        }),
        _ => return Err(invalid()),
    };
    Ok(Entry {
        name,
        kind,
        logical,
        allocated,
        modified_ns,
        links,
        identity,
    })
}

pub fn put_tree(
    out: &mut Vec<u8>,
    index: &Index,
    root: NodeId,
    cancel: &AtomicBool,
) -> io::Result<()> {
    let offset = out.len();
    u32out(out, 0);
    let mut queue = vec![(root, NONE)];
    let mut pos = 0;
    while pos < queue.len() {
        if pos.is_multiple_of(1024) && cancel.load(Ordering::Acquire) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
        }
        if queue.len() > MAX_NODES || out.len() > MAX_FRAME {
            return Err(invalid());
        }
        let (id, parent) = queue[pos];
        let n = &index.nodes()[id as usize];
        u32out(out, parent);
        put_entry(
            out,
            &Entry {
                name: n.name.clone(),
                kind: n.kind,
                logical: (n.kind == EntryKind::File).then_some(n.logical),
                allocated: if n.kind == EntryKind::File {
                    n.allocated
                } else {
                    None
                },
                modified_ns: n.modified_ns,
                identity: n.identity,
                links: n.link_identity.map(|_| 2),
            },
        )?;
        out.push(u8::from(n.own_complete));
        opt(out, n.verified_at);
        opt(out, n.aggregate_generation);
        if n.aggregate_generation.is_some() {
            u64out(out, n.logical);
            opt(out, n.allocated);
        }
        let mut c = n.first_child;
        while c != NONE {
            queue.push((c, pos as u32));
            c = index.nodes()[c as usize].next_sibling;
        }
        pos += 1;
    }
    out[offset..offset + 4].copy_from_slice(&(queue.len() as u32).to_le_bytes());
    Ok(())
}

pub fn get_tree(d: &mut Decoder<'_>, cancel: &std::sync::atomic::AtomicBool) -> io::Result<Index> {
    let count = d.u32()? as usize;
    if count == 0 || count > MAX_NODES {
        return Err(invalid());
    }
    let mut index = Index::new("root".into());
    if count as u64 > d.remaining / 15 {
        return Err(invalid());
    }
    let mut depths: Vec<u16> = Vec::new();
    for i in 0..count {
        if i.is_multiple_of(1024) && cancel.load(std::sync::atomic::Ordering::Acquire) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
        }
        depths.try_reserve(1).map_err(io::Error::other)?;
        let parent = d.u32()?;
        let entry = get_entry(d)?;
        if entry.name.as_encoded_bytes().contains(&0) {
            return Err(invalid());
        }
        let own = match d.byte()? {
            0 => false,
            1 => true,
            _ => return Err(invalid()),
        };
        let verified = d.opt()?;
        let aggregate_generation = d.opt()?;
        if aggregate_generation.is_some() && entry.kind != EntryKind::Directory {
            return Err(invalid());
        }
        let aggregate_sizes = if aggregate_generation.is_some() {
            Some((d.u64()?, d.opt()?))
        } else {
            None
        };
        if own
            && (matches!(entry.kind, EntryKind::Unknown | EntryKind::Boundary)
                || (entry.kind == EntryKind::File && entry.logical.is_none()))
        {
            return Err(invalid());
        }
        if i == 0 {
            if parent != NONE || entry.kind != EntryKind::Directory {
                return Err(invalid());
            }
            index.nodes[0].name = entry.name;
            index.nodes[0].own_complete = own;
            index.nodes[0].complete = own;
            index.nodes[0].verified_at = verified;
            index.nodes[0].aggregate_generation = aggregate_generation;
            if let Some((logical, allocated)) = aggregate_sizes {
                index.nodes[0].logical = logical;
                index.nodes[0].allocated = allocated;
            }
            depths.push(0);
        } else {
            if parent as usize >= i || index.nodes()[parent as usize].kind != EntryKind::Directory {
                return Err(invalid());
            }
            let p = Path::new(&entry.name);
            if p.components().count() != 1
                || !matches!(p.components().next(), Some(std::path::Component::Normal(_)))
            {
                return Err(invalid());
            }
            let depth = depths[parent as usize] + 1;
            if depth > 256 {
                return Err(invalid());
            }
            depths.push(depth);
            let id = index.try_add(parent, entry)?;
            index.nodes[id as usize].own_complete = own;
            index.nodes[id as usize].complete = own;
            index.nodes[id as usize].verified_at = verified;
            index.nodes[id as usize].aggregate_generation = aggregate_generation;
            if let Some((logical, allocated)) = aggregate_sizes {
                index.nodes[id as usize].logical = logical;
                index.nodes[id as usize].allocated = allocated;
            }
        }
    }
    // Sort IDs, borrowing the stored names, to check uniqueness without copying them.
    drop(depths);
    let mut ids = Vec::new();
    ids.try_reserve_exact(count - 1).map_err(io::Error::other)?;
    ids.extend(1..count as u32);
    ids.sort_unstable_by(|&a, &b| {
        let a = &index.nodes()[a as usize];
        let b = &index.nodes()[b as usize];
        a.parent.cmp(&b.parent).then_with(|| a.name.cmp(&b.name))
    });
    if cancel.load(Ordering::Acquire) {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
    }
    if ids.windows(2).any(|w| {
        let a = &index.nodes()[w[0] as usize];
        let b = &index.nodes()[w[1] as usize];
        a.parent == b.parent && a.name == b.name
    }) {
        return Err(invalid());
    }
    drop(ids);
    index.finish_decoding();
    if !index.validate_structure() {
        return Err(invalid());
    }
    Ok(index)
}

pub fn put_u64(out: &mut Vec<u8>, n: u64) {
    u64out(out, n);
}
pub fn put_u32(out: &mut Vec<u8>, n: u32) {
    u32out(out, n);
}

pub fn write_frame(mut out: impl Write, data: &[u8]) -> io::Result<u64> {
    if data.len() > MAX_FRAME {
        return Err(invalid());
    }
    out.write_all(&(data.len() as u64).to_le_bytes())?;
    out.write_all(data)?;
    out.write_all(&checksum(data).to_le_bytes())?;
    out.write_all(b"CMIT")?;
    Ok(data.len() as u64 + 20)
}
/// Decode directly from a buffered reader. The caller must keep the result
/// provisional until this function verifies the trailer.
pub fn read_frame<T>(
    input: &mut impl Read,
    available: u64,
    cancel: &AtomicBool,
    decode: impl FnOnce(&mut Decoder<'_>) -> io::Result<T>,
) -> io::Result<Option<(T, u64)>> {
    if available < 8 {
        return Ok(None);
    }
    let mut len = [0; 8];
    input.read_exact(&mut len)?;
    let len = u64::from_le_bytes(len);
    if len > MAX_FRAME as u64 {
        return Err(invalid());
    }
    if len + 20 > available {
        return Ok(None);
    }
    let (result, hash) = {
        let mut d = Decoder {
            input,
            remaining: len,
            hash: 0xcbf29ce484222325,
            cancel,
        };
        let result = decode(&mut d)?;
        if !d.done() {
            return Err(invalid());
        }
        (result, d.hash)
    };
    let mut trailer = [0; 12];
    input.read_exact(&mut trailer)?;
    if trailer[8..] != *b"CMIT" || trailer[..8] != hash.to_le_bytes() {
        return Err(invalid());
    }
    Ok(Some((result, len + 20)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_invalid_tree_parent_and_excessive_count() {
        let index = Index::new("root".into());
        let mut data = Vec::new();
        put_tree(&mut data, &index, 0, &AtomicBool::new(false)).unwrap();
        data[4..8].copy_from_slice(&0u32.to_le_bytes());
        let cancel = std::sync::atomic::AtomicBool::new(false);
        for payload in [data.as_slice(), &u32::MAX.to_le_bytes()] {
            let mut frame = Vec::new();
            write_frame(&mut frame, payload).unwrap();
            let len = frame.len() as u64;
            assert!(
                read_frame(&mut frame.as_slice(), len, &cancel, |d| get_tree(
                    d, &cancel
                ))
                .is_err()
            );
        }
    }
    #[test]
    fn rejects_parent_components_and_corrupt_frames() {
        assert!(put_path(&mut Vec::new(), Path::new("../escape")).is_err());
        let mut data = Vec::new();
        write_frame(&mut data, b"test").unwrap();
        data[8] ^= 1;
        let size = data.len() as u64;
        assert!(
            read_frame(&mut data.as_slice(), size, &AtomicBool::new(false), |d| {
                let mut bytes = [0; 4];
                d.read(&mut bytes)
            })
            .is_err()
        );
    }

    #[test]
    fn round_trip_deduplicates_hardlinks() {
        let mut index = Index::new("root".into());
        for name in ["a", "b"] {
            index.add(
                0,
                Entry {
                    name: name.into(),
                    kind: EntryKind::File,
                    logical: Some(7),
                    allocated: Some(512),
                    modified_ns: None,
                    links: Some(2),
                    identity: Some(FileIdentity { volume: 1, file: 2 }),
                },
                true,
            );
        }
        let cancel = AtomicBool::new(false);
        let mut data = Vec::new();
        put_tree(&mut data, &index, 0, &cancel).unwrap();
        let mut frame = Vec::new();
        write_frame(&mut frame, &data).unwrap();
        let size = frame.len() as u64;
        let (decoded, _) = read_frame(&mut frame.as_slice(), size, &cancel, |d| {
            get_tree(d, &cancel)
        })
        .unwrap()
        .unwrap();
        assert_eq!(decoded.nodes()[0].logical, 7);
        assert_eq!(decoded.nodes()[0].allocated, Some(512));
        let persisted = decoded.find(Path::new("a")).unwrap();
        assert_eq!(
            decoded.nodes()[persisted as usize].identity,
            Some(FileIdentity { volume: 1, file: 2 })
        );
        let cancelled = AtomicBool::new(true);
        assert!(
            read_frame(&mut frame.as_slice(), size, &cancelled, |d| get_tree(
                d, &cancelled
            ))
            .is_err()
        );
    }
}
